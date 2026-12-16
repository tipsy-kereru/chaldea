//! Cooperative admission. A supervisor crash must not release a possibly live child.
use crate::store::validate_state_dir;
use anyhow::{ensure, Context, Result};
use chaldea_settings::Resolved;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) const LEDGER: &str = "runtime-slots-v1";

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct Capacity(String);

#[derive(Debug, PartialEq)]
pub(crate) struct Limits {
    root: PathBuf,
    workers: u64,
    reviewers: u64,
    heavy: u64,
    memory: u64,
}

impl Limits {
    pub fn take(root: PathBuf, view: &mut Resolved) -> Self {
        let mut limit = |key, default| {
            view.remove(key)
                .map_or(default, |v| v.value.as_u64().unwrap())
        };
        Self {
            root: root.join(LEDGER),
            workers: limit("max_workers", u64::MAX),
            reviewers: limit("max_reviewers", u64::MAX),
            heavy: limit("max_heavy_jobs", u64::MAX),
            // A command or agent can both build and measure; never infer a cheaper class from argv.
            memory: limit("min_free_memory_mib", 0)
                .max(limit("min_build_memory_mib", 0))
                .max(limit("min_measurement_memory_mib", 0)),
        }
    }

    fn check_memory(&self) -> Result<()> {
        if self.memory > 0 {
            let available = available_mib().context("Cannot measure available physical memory")?;
            ensure!(
                available >= self.memory,
                Capacity(format!(
                    "Available memory {available} MiB below {} MiB requirement",
                    self.memory
                ))
            );
        }
        Ok(())
    }
}

#[cfg(windows)]
fn available_mib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut info = MEMORYSTATUSEX::default();
    info.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: the writable structure has the API's required size and lifetime.
    (unsafe { GlobalMemoryStatusEx(&mut info) } != 0).then_some(info.ullAvailPhys >> 20)
}

#[cfg(target_os = "linux")]
fn available_mib() -> Option<u64> {
    let data = fs::read_to_string("/proc/meminfo").ok()?;
    let free = data
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    Some(free.trim().strip_suffix(" kB")?.parse::<u64>().ok()? / 1024)
}

#[cfg(target_os = "macos")]
fn available_mib() -> Option<u64> {
    // Count only immediately free pages, not potentially reclaimable cache.
    let out = std::process::Command::new("/usr/bin/vm_stat")
        .env_clear()
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let data = std::str::from_utf8(&out.stdout).ok()?;
    let size = data
        .split_once("page size of ")?
        .1
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    let free = data
        .lines()
        .find_map(|line| line.strip_prefix("Pages free:"))?;
    Some(
        free.trim()
            .strip_suffix('.')?
            .parse::<u64>()
            .ok()?
            .checked_mul(size)?
            >> 20,
    )
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn available_mib() -> Option<u64> {
    None
}

struct Guard(File);
impl Guard {
    fn lock(root: &Path) -> Result<Self> {
        let path = root.join("admission.lock");
        validate_state_dir(&path, &[])?;
        if path.try_exists()? {
            ensure!(path.is_file(), "Invalid host admission lock");
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.lock()?;
        Ok(Self(file))
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[derive(Debug, Default)]
pub(crate) struct Permit {
    slot: Option<PathBuf>,
    verification: Option<PathBuf>,
    running: bool,
}

impl Permit {
    pub fn reserve(limits: Option<&Limits>, role: &str) -> Result<Self> {
        let Some(limits) = limits else {
            return Ok(Self::default());
        };
        let root = &limits.root;
        validate_state_dir(root, &[])?;
        fs::create_dir_all(root)?;
        let _lock = Guard::lock(root)?;
        let mut cap = match role {
            "worker" => limits.workers,
            "reviewer" => limits.reviewers,
            "dod" => u64::MAX,
            _ => anyhow::bail!("Unknown resource role"),
        };
        let requested = cap;
        let mut heavy = limits.heavy;
        let (mut same, mut total) = (0, 0);
        for item in fs::read_dir(root)? {
            let entry = item?;
            let name = entry.file_name();
            if name == "admission.lock" {
                continue;
            }
            let name = name.to_str().context("Unknown host reservation")?;
            let parts: Vec<_> = name.split('.').collect();
            ensure!(
                entry.file_type()?.is_dir()
                    && parts.len() == 5
                    && matches!(parts[0], "worker" | "reviewer" | "dod"),
                "Unrecognized host reservation"
            );
            parts[3].parse::<u32>()?;
            Uuid::parse_str(parts[4])?;
            let role_limit = parts[1].parse::<u64>()?;
            heavy = heavy.min(parts[2].parse()?);
            if role == parts[0] {
                same += 1;
                cap = cap.min(role_limit);
            }
            total += 1;
        }
        ensure!(
            same < cap,
            Capacity(format!("No available {role} slot (limit {cap})"))
        );
        ensure!(
            total < heavy,
            Capacity(format!("No available heavy job slot (limit {heavy})"))
        );
        limits.check_memory()?;
        let slot = root.join(format!(
            "{role}.{requested}.{}.{}.{}",
            limits.heavy,
            std::process::id(),
            Uuid::new_v4().simple()
        ));
        fs::create_dir(&slot)?;
        Ok(Self {
            slot: Some(slot),
            verification: None,
            running: false,
        })
    }

    pub fn check(&self, limits: Option<&Limits>) -> Result<()> {
        if let Some(slot) = &self.slot {
            let limits = limits.context("Missing host settings")?;
            validate_state_dir(slot, &[])?;
            ensure!(
                slot.parent() == Some(&limits.root) && slot.is_dir(),
                "Host reservation lost"
            );
            limits.check_memory()?;
        }
        Ok(())
    }

    pub fn protect_verification(&mut self, path: PathBuf) -> Result<()> {
        fs::create_dir(&path).context("Cannot reserve worktree for verification")?;
        self.verification = Some(path);
        Ok(())
    }

    pub fn retain_verification(&mut self) {
        // Never clear an unsettled failure on behalf of a new manager.
        self.verification = None;
    }

    pub fn started(&mut self) {
        self.running = true;
    }
    pub fn finished(&mut self) {
        self.running = false;
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if !self.running {
            if let Some(path) = &self.verification {
                if let Err(error) = fs::remove_dir(path) {
                    eprintln!("Verification reservation not released: {error}");
                }
            }
        }
        if let Some(slot) = &self.slot {
            if !self.running {
                if let Ok(_guard) = Guard::lock(slot.parent().unwrap()) {
                    // Failure leaves a conservative occupied slot, never an extra allowance.
                    if let Err(err) = fs::remove_dir(slot) {
                        eprintln!("Host reservation not released: {err}");
                    }
                } else {
                    eprintln!(
                        "Cannot lock host ledger for release; inspect outstanding reservations"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn limits(root: &Path) -> Limits {
        Limits {
            root: root.join("slots"),
            workers: 1,
            reviewers: 1,
            heavy: 2,
            memory: 0,
        }
    }

    #[test]
    fn simultaneous_contenders_cannot_share_the_last_slot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let limits = limits(dir.path());
        let barrier = Barrier::new(2);
        let acquire = || {
            barrier.wait();
            let result = Permit::reserve(Some(&limits), "worker");
            barrier.wait();
            result.is_ok()
        };
        std::thread::scope(|s| {
            let other = s.spawn(acquire);
            assert_ne!(acquire(), other.join().unwrap());
        });
        let _next = Permit::reserve(Some(&limits), "worker")?;
        Ok(())
    }

    #[test]
    fn live_limits_apply_across_roles_and_uncertain_exit_retains_capacity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut l = limits(dir.path());
        let worker = Permit::reserve(Some(&l), "worker")?;
        l.workers = 2;
        assert!(Permit::reserve(Some(&l), "worker").is_err());
        let mut review = Permit::reserve(Some(&l), "reviewer")?;
        assert!(Permit::reserve(Some(&l), "dod").is_err());
        drop(worker);
        let command = Permit::reserve(Some(&l), "dod")?;
        drop(command);
        review.started();
        drop(review);
        assert!(Permit::reserve(Some(&l), "reviewer").is_err());
        let mut worker = Permit::reserve(Some(&l), "worker")?;
        worker.started();
        worker.finished();
        drop(worker);
        assert!(Permit::reserve(Some(&l), "dod").is_ok());
        Ok(())
    }

    #[test]
    fn memory_and_ownership_are_checked_again_at_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut l = limits(dir.path());
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        assert!(available_mib().is_some());
        let permit = Permit::reserve(Some(&l), "worker")?;
        l.memory = u64::MAX;
        assert!(permit.check(Some(&l)).is_err());
        assert!(Permit::reserve(Some(&l), "reviewer").is_err());
        l.memory = 0;
        fs::remove_dir(permit.slot.as_ref().unwrap())?;
        assert!(permit.check(Some(&l)).is_err());
        fs::write(l.root.join("unknown"), "not a reservation")?;
        assert!(Permit::reserve(Some(&l), "worker").is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn redirected_ledger_cannot_write_outside_host_root() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let victim = tempfile::tempdir()?;
        let l = limits(dir.path());
        std::os::unix::fs::symlink(victim.path(), &l.root)?;
        assert!(Permit::reserve(Some(&l), "worker").is_err());
        assert!(fs::read_dir(victim.path())?.next().is_none());
        Ok(())
    }
}
