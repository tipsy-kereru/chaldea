use super::ProcessStarted;
use crate::disk_gate::{exit_code, isolate_git};
use crate::process_fence::{get_process_start_marker, terminate_single_pid};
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
        fence: Option<(&crate::store::StateStore, super::TurnRequest<'_>)>,
    ) -> Result<Option<Captured>> {
        let start = Instant::now();
        let remaining = || timeout.saturating_sub(start.elapsed());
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
        for _ in 0..count {
            match rx.recv_timeout(remaining()) {
                Ok((2, result)) => {
                    result.map_err(IncompletePrompt)?;
                }
                Ok((index, result)) => streams[index] = result?,
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(anyhow!("child I/O thread exited unexpectedly"))
                }
            }
        }
        let Some(status) = self.child.wait_timeout(remaining())? else {
            return Ok(None);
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
        .communicate(Some("review".into()), Duration::from_secs(2), None, None)
        .unwrap_err();
    assert!(error.is::<io::Error>(), "{error:#}");
    Ok(())
}
