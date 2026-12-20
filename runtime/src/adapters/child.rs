use super::{ProcessStarted, TurnRequest};
use crate::disk_gate::{
    check_allowed_paths, exit_code, isolate_git, snapshot_worktree, WorktreeSnapshot,
};
use crate::process_fence::{get_process_start_marker, terminate_single_pid};
use crate::store::StateStore;
use anyhow::{anyhow, Result};
use std::{
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

#[derive(Debug)]
pub struct Captured {
    pub code: i64,
    pub stdout: String,
    pub stderr: String,
}

pub(super) struct WorkerWindow {
    interval: Duration,
    pub maximum: Duration,
    next: Instant,
    cap: Option<Instant>,
    previous: Option<WorktreeSnapshot>,
}

impl WorkerWindow {
    pub fn new(store: &StateStore, request: TurnRequest<'_>) -> Result<Option<Self>> {
        let now = Instant::now();
        let Some((interval, max, budget)) = store.worker_timing(&request.run.run_id)? else {
            return Ok(None);
        };
        let previous = if interval < max.min(budget) {
            let disk = snapshot_worktree(Path::new(&request.run.worktree_path))?;
            anyhow::ensure!(disk.git_ok, "Cannot observe worker baseline");
            Some(disk)
        } else {
            None
        };
        let cap = now.checked_add(budget);
        let maximum = max.min(budget.saturating_sub(now.elapsed()));
        anyhow::ensure!(!maximum.is_zero(), "Worker budget expired during setup");
        Ok(Some(Self {
            interval,
            maximum,
            next: now,
            cap,
            previous,
        }))
    }

    // Charge setup and candidate rechecks to the run, not to the worker's prompt interval.
    fn arm(&mut self) -> Result<()> {
        let now = Instant::now();
        let end = now + self.maximum;
        let cap = self.cap.map_or(end, |limit| limit.min(end));
        anyhow::ensure!(now < cap, "Worker budget expired before handoff");
        self.cap = Some(cap);
        self.next = (now + self.interval).min(cap);
        Ok(())
    }

    fn extend(&mut self, store: &StateStore, request: TurnRequest<'_>) -> bool {
        let Some(cap) = self.cap else { return false };
        if self.next >= cap || Instant::now() >= cap {
            return false;
        }
        let Some(before) = self.previous.take() else {
            return false;
        };
        let store = store.clone();
        let id = request.run.run_id.clone();
        let epoch = request.run.owner_epoch;
        let attempt = request.attempt.attempt_id;
        let allowed = request.task.allowed_paths.clone();
        // Never let a slow Git or SQLite probe push the process past the absolute cap.
        let (tx, rx) = mpsc::channel();
        let probe = move || -> Result<()> {
            let run = store.get_run(&id)?;
            let root = Path::new(&run.worktree_path);
            let disk = snapshot_worktree(root)?;
            if disk.staged_digest == before.staged_digest
                && disk.content_changed(&before)
                && check_allowed_paths(root, &before, &disk, &allowed, false)?.is_empty()
                && store.workflow_baseline_matches(&run, Some(&disk.rev_id))?
                && store.limit_reason(&id, None)?.is_none()
            {
                let current = store.get_run(&id)?;
                if current.owner_epoch == epoch
                    && current.active_writer_attempt_id == Some(attempt)
                    && crate::store::launch_allowed(&current)
                {
                    let _ = tx.send(disk);
                }
            }
            Ok(())
        };
        if thread::Builder::new().spawn(probe).is_err() {
            return false;
        }
        let wait = cap
            .saturating_duration_since(Instant::now())
            .min(self.interval)
            .min(Duration::from_secs(5));
        let Ok(disk) = rx.recv_timeout(wait) else {
            return false;
        };
        self.previous = Some(disk);
        self.next = (Instant::now() + self.interval).min(cap);
        Instant::now() < cap
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Worker timed out after prompt delivery and confirmed exit")]
pub(super) struct WorkerTimeout(pub Captured);

pub(super) struct OwnedChild {
    child: Child,
    pub pid: u32,
    pub marker: Option<String>,
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        // Also runs if persisting the PID loses its lease or the callback unwinds.
        let check = terminate_single_pid(self.pid, self.marker.as_deref(), 1.5);
        if !check.confirmed_exited && self.marker.is_none() {
            let _ = self.child.kill();
        }
        if !matches!(self.child.wait_timeout(Duration::from_secs(3)), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait_timeout(Duration::from_secs(2));
        }
    }
}

fn read_text(mut pipe: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Ok(if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    })
}

impl OwnedChild {
    pub fn spawn(
        binary: &str,
        args: &[impl AsRef<std::ffi::OsStr>],
        cwd: &Path,
    ) -> io::Result<Self> {
        let child = isolate_git(&mut Command::new(binary))
            .env("CHALDEA_MANAGED_TURN", "1")
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pid = child.id();
        Ok(Self {
            child,
            pid,
            marker: get_process_start_marker(pid),
        })
    }

    // Keep partial writes distinct from a closed pipe before the first byte.
    pub fn communicate(
        &mut self,
        input: Option<String>,
        timeout: Duration,
        started: Option<&mut ProcessStarted<'_>>,
        fence: Option<(&StateStore, TurnRequest<'_>)>,
        mut window: Option<WorkerWindow>,
    ) -> Result<Option<Captured>> {
        let start = Instant::now();
        // Drain both pipes while writing stdin: any one of them can fill before the child exits.
        let (tx, rx) = mpsc::channel();
        let mut stdin = self.child.stdin.take().unwrap();
        let stdout = self.child.stdout.take().unwrap();
        let stderr = self.child.stderr.take().unwrap();
        let out_tx = tx.clone();
        thread::Builder::new().spawn(move || {
            let _ = out_tx.send((0, read_text(stdout)));
        })?;
        let err_tx = tx.clone();
        thread::Builder::new().spawn(move || {
            let _ = err_tx.send((1, read_text(stderr)));
        })?;
        let count = if let Some(input) = input {
            if let Some(started) = started {
                started(self.pid, self.marker.as_deref(), None)?;
            }
            let mut first = || -> Result<usize> {
                if let Some(w) = &mut window {
                    w.arm()?;
                }
                let n = stdin.write(&input.as_bytes()[..input.len().min(512)])?;
                anyhow::ensure!(n > 0, "No prompt bytes written");
                Ok(n)
            };
            let n = if let Some((store, request)) = fence {
                store.handoff(request.attempt, request.run.owner_epoch, self.pid, first)?
            } else {
                first()?
            };
            if n == input.len() {
                drop(stdin);
                drop(tx);
                2
            } else {
                thread::Builder::new()
                    .spawn(move || {
                        let result = stdin.write_all(&input.as_bytes()[n..]);
                        drop(stdin);
                        let _ = tx.send((2, result.map(|_| String::new())));
                    })
                    .map_err(IncompletePrompt)?;
                3
            }
        } else {
            drop(stdin);
            drop(tx);
            2
        };
        let mut streams = [String::new(), String::new()];
        let mut delivered = count == 2;
        let mut pending = count;
        let status = loop {
            let left = match &window {
                Some(w) => w.next.saturating_duration_since(Instant::now()),
                None => timeout.saturating_sub(start.elapsed()),
            };
            if pending > 0 {
                match rx.recv_timeout(left) {
                    Ok((index, result)) => {
                        if index == 2 {
                            result.map_err(IncompletePrompt)?;
                            delivered = true;
                        } else {
                            streams[index] = result?;
                        }
                        pending -= 1;
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(anyhow!("child I/O thread exited unexpectedly"))
                    }
                }
            } else if let Some(status) = self.child.wait_timeout(left)? {
                break status;
            }
            let (Some(w), Some((store, request))) = (&mut window, fence) else {
                return Ok(None);
            };
            if !delivered || self.marker.is_none() || self.child.try_wait()?.is_some() {
                return Ok(None);
            }
            if w.extend(store, request) {
                continue;
            }
            if self.child.try_wait()?.is_some() {
                return Ok(None);
            }
            // npm .cmd launchers own the actual Windows worker as a descendant.
            #[cfg(windows)]
            if !terminate_single_pid(self.pid, self.marker.as_deref(), 1.5).confirmed_exited {
                return Ok(None);
            }
            #[cfg(not(windows))]
            if self.child.kill().is_err() {
                return Ok(None);
            }
            let Some(status) = self.child.wait_timeout(Duration::from_secs(2))? else {
                return Ok(None);
            };
            // An inherited open pipe or an I/O failure leaves the outcome uncertain.
            for _ in 0..pending {
                let Ok((index, Ok(text))) = rx.recv_timeout(Duration::from_secs(1)) else {
                    return Ok(None);
                };
                streams[index] = text;
            }
            let [stdout, stderr] = streams;
            return Err(WorkerTimeout(Captured {
                code: exit_code(status),
                stdout,
                stderr,
            })
            .into());
        };
        let [stdout, stderr] = streams;
        Ok(Some(Captured {
            code: exit_code(status),
            stdout,
            stderr,
        }))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Prompt partially sent: {0}")]
pub(super) struct IncompletePrompt(io::Error);

#[cfg(test)]
#[test]
fn exited_child_cannot_supply_evidence_for_an_unwritten_prompt() -> Result<()> {
    let mut child = OwnedChild::spawn("git", &["--version"], &std::env::current_dir()?)?;
    let pipe = child.child.stdin.take();
    assert!(child.child.wait()?.success());
    child.child.stdin = pipe;
    let error = child
        .communicate(
            Some("review".into()),
            Duration::from_secs(2),
            None,
            None,
            None,
        )
        .unwrap_err();
    assert!(error.is::<io::Error>(), "{error:#}");
    Ok(())
}
