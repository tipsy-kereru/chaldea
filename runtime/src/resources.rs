//! Cooperative admission. A supervisor crash must not release a possibly live child.
use crate::store::validate_state_dir;
use anyhow::{ensure, Context, Result};
use chaldea_settings::Resolved;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) mod recovery;

pub(crate) const LEDGER: &str = "runtime-slots-v1";

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct Capacity(String);

#[derive(Debug, PartialEq)]
pub(crate) struct Limits {
    root: PathBuf,
    worktree: PathBuf,
    workers: u64,
    reviewers: u64,
    heavy: u64,
    floors: Resources<u64>,
}

#[derive(Debug, Default, PartialEq, serde::Serialize)]
struct Resources<T> {
    free_memory_mib: T,
    free_disk_mib: T,
    cpu_threads: T,
}

impl Limits {
    pub fn take(root: PathBuf, view: &mut Resolved, worktree: &Path) -> Self {
        let mut limit = |key, default| {
            view.remove(key)
                .map_or(default, |v| v.value.as_u64().unwrap())
        };
        Self {
            root: root.join(LEDGER),
            worktree: worktree.to_owned(),
            workers: limit("max_workers", u64::MAX),
            reviewers: limit("max_reviewers", u64::MAX),
            heavy: limit("max_heavy_jobs", u64::MAX),
            floors: Resources {
                // A command or agent can both build and measure; never infer a cheaper class from argv.
                free_memory_mib: limit("min_free_memory_mib", 0)
                    .max(limit("min_build_memory_mib", 0))
                    .max(limit("min_measurement_memory_mib", 0)),
                free_disk_mib: limit("min_free_disk_mib", 0),
                cpu_threads: limit("min_cpu_threads", 0),
            },
        }
    }

    fn check_floors(&self) -> Result<()> {
        self.floors
            .check(&self.floors.measure(&self.worktree, false))
    }
}

impl Resources<u64> {
    fn measure(&self, worktree: &Path, preview: bool) -> Resources<Option<u64>> {
        Resources {
            free_memory_mib: (preview || self.free_memory_mib > 0)
                .then(available_mib)
                .flatten(),
            free_disk_mib: (preview || self.free_disk_mib > 0)
                .then(|| disk_mib(worktree))
                .flatten(),
            cpu_threads: (preview || self.cpu_threads > 0)
                .then(|| {
                    std::thread::available_parallelism()
                        .ok()
                        .map(|n| n.get() as u64)
                })
                .flatten(),
        }
    }

    fn check(&self, observed: &Resources<Option<u64>>) -> Result<()> {
        for (name, unit, floor, reading) in [
            (
                "memory",
                " MiB",
                self.free_memory_mib,
                observed.free_memory_mib,
            ),
            (
                "worktree disk",
                " MiB",
                self.free_disk_mib,
                observed.free_disk_mib,
            ),
            ("CPU threads", "", self.cpu_threads, observed.cpu_threads),
        ] {
            if floor == 0 {
                continue;
            }
            let available = reading.with_context(|| format!("Cannot measure available {name}"))?;
            ensure!(
                available >= floor,
                Capacity(format!(
                    "Available {name} {available}{unit} below {floor}{unit} requirement"
                ))
            );
        }
        Ok(())
    }
}

#[cfg(windows)]
fn disk_mib(worktree: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut path: Vec<u16> = worktree.as_os_str().encode_wide().collect();
    if path.contains(&0) {
        return None;
    }
    path.push(0);
    let mut available = 0;
    // SAFETY: path is terminated; only caller-available bytes are requested.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available >> 20)
}

#[cfg(unix)]
fn disk_mib(worktree: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let path = CString::new(worktree.as_os_str().as_bytes()).ok()?;
    let mut info = MaybeUninit::uninit();
    // SAFETY: the path stays live and statvfs initializes the output on success.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), info.as_mut_ptr()) != 0 {
            return None;
        }
        info.assume_init()
    };
    let blocks = u64::try_from(info.f_bavail).ok()?;
    Some(blocks.checked_mul(info.f_frsize as u64)? >> 20)
}

#[cfg(not(any(windows, unix)))]
fn disk_mib(_: &Path) -> Option<u64> {
    None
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

fn parse_slot(name: &str) -> Result<(&str, u64, u64, u32, Uuid)> {
    let mut parts = name.split('.');
    let mut next = || parts.next().context("Unrecognized host reservation");
    let role = next()?;
    ensure!(
        matches!(role, "worker" | "reviewer" | "dod"),
        "Unrecognized host reservation"
    );
    let role_limit = next()?.parse()?;
    let heavy_limit = next()?.parse()?;
    let pid = next()?.parse()?;
    let nonce = Uuid::parse_str(next()?)?;
    ensure!(parts.next().is_none(), "Unrecognized host reservation");
    Ok((role, role_limit, heavy_limit, pid, nonce))
}

struct Slots<'a> {
    role: &'a str,
    requested: u64,
    role_limit: u64,
    role_used: u64,
    heavy_limit: u64,
    heavy_used: u64,
}

impl<'a> Slots<'a> {
    fn new(limits: &Limits, role: &'a str) -> Result<Self> {
        let requested = match role {
            "worker" => limits.workers,
            "reviewer" => limits.reviewers,
            "dod" => u64::MAX,
            _ => anyhow::bail!("Unknown resource role"),
        };
        Ok(Self {
            role,
            requested,
            role_limit: requested,
            role_used: 0,
            heavy_limit: limits.heavy,
            heavy_used: 0,
        })
    }

    fn count(&mut self, root: &Path) -> Result<()> {
        for item in fs::read_dir(root)? {
            let entry = item?;
            let name = entry.file_name();
            if name == "admission.lock" {
                ensure!(entry.file_type()?.is_file(), "Invalid host admission lock");
                continue;
            }
            ensure!(entry.file_type()?.is_dir(), "Unrecognized host reservation");
            let (role, role_limit, heavy_limit, _, _) =
                parse_slot(name.to_str().context("Unknown host reservation")?)?;
            self.heavy_limit = self.heavy_limit.min(heavy_limit);
            if role == self.role {
                self.role_used += 1;
                self.role_limit = self.role_limit.min(role_limit);
            }
            self.heavy_used += 1;
        }
        Ok(())
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.role_used < self.role_limit,
            Capacity(format!(
                "No available {} slot (limit {})",
                self.role, self.role_limit
            ))
        );
        ensure!(
            self.heavy_used < self.heavy_limit,
            Capacity(format!(
                "No available heavy job slot (limit {})",
                self.heavy_limit
            ))
        );
        Ok(())
    }
}

// Advisory only: don't create a ledger, lock file or reservation.
pub(crate) fn preview(limits: Option<&Limits>, role: &str, worktree: &Path) -> Result<Value> {
    let mut slots = None;
    let mut status = Ok(());
    let unset = Resources::default();
    let required = if let Some(limits) = limits {
        ensure!(worktree == limits.worktree, "Resource worktree mismatch");
        validate_state_dir(&limits.root, &[])?;
        let mut counts = Slots::new(limits, role)?;
        if limits.root.try_exists()? {
            counts.count(&limits.root)?;
        }
        status = counts.check();
        slots = Some(json!({
            "role_used": counts.role_used,
            "role_limit": (counts.role_limit != u64::MAX).then_some(counts.role_limit),
            "heavy_used": counts.heavy_used,
            "heavy_limit": (counts.heavy_limit != u64::MAX).then_some(counts.heavy_limit),
        }));
        &limits.floors
    } else {
        &unset
    };
    let observed = required.measure(worktree, true);
    let reason = status.and_then(|_| required.check(&observed)).err();
    Ok(json!({
        "ok": reason.is_none(),
        "reason": reason.map(|e| e.to_string()),
        "role": role,
        "slots": slots,
        "required": required,
        "observed": observed,
    }))
}

#[derive(Debug, Default)]
pub(crate) struct Permit {
    slot: Option<PathBuf>,
    owner: Option<PathBuf>,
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
        let mut slots = Slots::new(limits, role)?;
        slots.count(root)?;
        slots.check()?;
        limits.check_floors()?;
        let slot = root.join(format!(
            "{role}.{}.{}.{}.{}",
            slots.requested,
            limits.heavy,
            std::process::id(),
            Uuid::new_v4().simple()
        ));
        fs::create_dir(&slot)?;
        Ok(Self {
            slot: Some(slot),
            owner: None,
            verification: None,
            running: false,
        })
    }

    pub fn check(&self, limits: Option<&Limits>, role: &str) -> Result<()> {
        if let Some(slot) = &self.slot {
            let limits = limits.context("Missing host settings")?;
            let (held, cap, heavy, _, _) = parse_slot(
                slot.file_name()
                    .and_then(|s| s.to_str())
                    .context("Invalid slot")?,
            )?;
            ensure!(
                held == role && cap == Slots::new(limits, role)?.requested && heavy == limits.heavy,
                "Host reservation no longer matches role or limits"
            );
            validate_state_dir(slot, &[])?;
            ensure!(
                slot.parent() == Some(&limits.root) && slot.is_dir(),
                "Host reservation lost"
            );
            if let Some(owner) = &self.owner {
                validate_state_dir(owner, &[])?;
                ensure!(owner.is_dir(), "Host reservation ownership lost");
            }
            limits.check_floors()?;
        } else {
            ensure!(limits.is_none(), "Missing host reservation");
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
                    if let Err(err) = recovery::remove_slot(slot, self.owner.as_deref()) {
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
            worktree: root.to_owned(),
            workers: 1,
            reviewers: 1,
            heavy: 2,
            floors: Resources::default(),
        }
    }

    #[test]
    fn preview_is_read_only_and_counts_live_stricter_limits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut l = limits(root);
        l.heavy = 1;
        assert_eq!(preview(Some(&l), "worker", root)?["ok"], true);
        assert!(!l.root.exists());
        let permit = Permit::reserve(Some(&l), "worker")?;
        l.workers = 2;
        l.heavy = 2;
        let worker = preview(Some(&l), "worker", root)?;
        assert_eq!(worker["ok"], false);
        assert_eq!(worker["slots"]["role_used"], 1);
        assert_eq!(worker["slots"]["role_limit"], 1);
        let dod = preview(Some(&l), "dod", root)?;
        assert_eq!(dod["ok"], false);
        assert_eq!(dod["slots"]["heavy_used"], 1);
        assert_eq!(dod["slots"]["heavy_limit"], 1);
        assert!(dod["reason"].as_str().unwrap().contains("heavy job"));
        drop(permit);
        assert_eq!(preview(Some(&l), "worker", root)?["ok"], true);
        fs::write(l.root.join("unknown"), "not a reservation")?;
        assert!(preview(Some(&l), "worker", root).is_err());
        Ok(())
    }

    #[test]
    fn resolved_floors_require_all_three_readings_at_the_stricter_bound() -> Result<()> {
        use chaldea_settings::{resolve, Document, Scope::*};

        let mut view = resolve(
            &Document::empty(Global),
            &Document::parse(
                Project,
                br#"{"version":1,"min_build_memory_mib":8,"min_free_disk_mib":16,"min_cpu_threads":2}"#,
            )?,
            &Document::empty(Session),
            &Document::parse(
                Host,
                br#"{"version":1,"min_free_memory_mib":2,"min_free_disk_mib":4,"min_cpu_threads":3}"#,
            )?,
            true,
        )?;
        let limits = Limits::take(PathBuf::from("host"), &mut view, Path::new("checkout"));
        let mut observed = Resources {
            free_memory_mib: Some(8),
            free_disk_mib: Some(16),
            cpu_threads: Some(3),
        };
        limits.floors.check(&observed)?;
        observed.cpu_threads = None;
        assert!(limits.floors.check(&observed).is_err());
        observed.cpu_threads = Some(2);
        assert!(limits.floors.check(&observed).is_err());
        observed.cpu_threads = Some(3);
        observed.free_disk_mib = Some(15);
        assert!(limits.floors.check(&observed).is_err());
        observed.free_disk_mib = Some(16);
        observed.free_memory_mib = Some(7);
        assert!(limits.floors.check(&observed).is_err());
        Ok(())
    }

    #[test]
    fn missing_worktree_reading_blocks_only_a_required_disk_floor() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let worktree = dir.path().join("checkout");
        fs::create_dir(&worktree)?;
        let mut l = limits(dir.path());
        l.worktree = worktree.clone();
        let permit = Permit::reserve(Some(&l), "worker")?;
        #[cfg(any(windows, unix))]
        assert!(disk_mib(&worktree).is_some());
        fs::remove_dir(&worktree)?;
        assert_eq!(preview(Some(&l), "reviewer", &worktree)?["ok"], true);
        l.floors.free_disk_mib = 1;
        let state = preview(Some(&l), "reviewer", &worktree)?;
        assert_eq!(state["ok"], false);
        assert_eq!(state["required"]["free_disk_mib"], 1);
        assert!(state["observed"]["free_disk_mib"].is_null());
        assert!(state["reason"].as_str().unwrap().contains("disk"));
        assert!(permit.check(Some(&l), "worker").is_err());
        assert!(Permit::reserve(Some(&l), "reviewer").is_err());
        Ok(())
    }

    #[test]
    fn disk_and_cpu_shortages_deny_reservation_and_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut l = limits(dir.path());
        let permit = Permit::reserve(Some(&l), "worker")?;
        for resource in ["free_disk_mib", "cpu_threads"] {
            l.floors = Resources::default();
            if resource == "cpu_threads" {
                l.floors.cpu_threads = u64::MAX;
            } else {
                l.floors.free_disk_mib = u64::MAX;
            }
            let state = preview(Some(&l), "dod", dir.path())?;
            assert_eq!(state["ok"], false);
            assert_eq!(state["required"][resource], u64::MAX);
            assert!(permit.check(Some(&l), "worker").is_err());
            assert!(Permit::reserve(Some(&l), "dod").is_err());
        }
        Ok(())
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
    fn launch_requires_the_reserved_role_and_current_caps() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut limits = limits(dir.path());
        let permit = Permit::reserve(Some(&limits), "worker")?;
        permit.check(Some(&limits), "worker")?;
        assert!(Permit::default().check(Some(&limits), "worker").is_err());
        assert!(permit.check(Some(&limits), "reviewer").is_err());
        limits.heavy = 1;
        assert!(permit.check(Some(&limits), "worker").is_err());
        Ok(())
    }

    #[test]
    fn memory_and_ownership_are_checked_again_at_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut l = limits(dir.path());
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        assert!(available_mib().is_some());
        let permit = Permit::reserve(Some(&l), "worker")?;
        l.floors.free_memory_mib = u64::MAX;
        assert!(permit.check(Some(&l), "worker").is_err());
        assert!(Permit::reserve(Some(&l), "reviewer").is_err());
        l.floors.free_memory_mib = 0;
        fs::remove_dir(permit.slot.as_ref().unwrap())?;
        assert!(permit.check(Some(&l), "worker").is_err());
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
