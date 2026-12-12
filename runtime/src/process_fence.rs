//! Verify one run-owned process. An unavailable identity is not proof of exit.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessExitCheck {
    pub confirmed_exited: bool,
    pub reason: &'static str,
}

fn check(confirmed_exited: bool, reason: &'static str) -> ProcessExitCheck {
    ProcessExitCheck {
        confirmed_exited,
        reason,
    }
}

#[cfg(windows)]
mod os {
    use super::{check, ProcessExitCheck};
    use std::{
        io,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        path::PathBuf,
        process::Command,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, FILETIME, STILL_ACTIVE},
        System::Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };

    fn open(pid: u32) -> io::Result<OwnedHandle> {
        // SAFETY: OpenProcess returns a new, pointer-sized handle or NULL; only OwnedHandle closes it.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn creation(handle: &OwnedHandle) -> Option<String> {
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: handle remains owned throughout the query and each out-pointer is distinct.
        let ok = unsafe {
            GetProcessTimes(
                handle.as_raw_handle(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        };
        (ok != 0).then(|| format!("{}:{}", created.dwHighDateTime, created.dwLowDateTime))
    }

    pub fn marker(pid: u32) -> Option<String> {
        creation(&open(pid).ok()?)
    }

    pub fn alive(pid: u32, expected: Option<&str>) -> Option<bool> {
        let handle = match open(pid) {
            Ok(handle) => handle,
            Err(e) if e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) => {
                return Some(false)
            }
            Err(_) => return None,
        };
        let mut code = 0;
        // SAFETY: the same open handle is used for both exit and creation-time queries.
        if unsafe { GetExitCodeProcess(handle.as_raw_handle(), &mut code) } == 0 {
            return None;
        }
        if code != STILL_ACTIVE as u32 {
            return Some(false);
        }
        match expected {
            Some(start) => Some(creation(&handle)? == start),
            None => Some(true),
        }
    }

    pub fn terminate(pid: u32, expected: Option<&str>) -> Result<(), ProcessExitCheck> {
        // Keep the kernel object pinned across the final marker check and targeted tree cleanup.
        let handle = open(pid).map_err(|_| check(false, "identity_unverifiable"))?;
        if let Some(start) = expected {
            let actual =
                creation(&handle).ok_or_else(|| check(false, "start_marker_unverifiable"))?;
            if actual != start {
                return Err(check(true, "pid_reused_original_exited"));
            }
        }
        let root =
            std::env::var_os("SystemRoot").ok_or_else(|| check(false, "identity_unverifiable"))?;
        Command::new(PathBuf::from(root).join("System32").join("taskkill.exe"))
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()
            .map_err(|_| check(false, "signal_permission_denied"))?;
        Ok(())
    }
}

#[cfg(any(target_os = "linux", test))]
fn linux_alive(stat: Option<(u8, String)>, expected: Option<&str>) -> Option<bool> {
    // A successful signal 0 followed by an unreadable /proc stat does not prove exit.
    let (state, actual) = stat?;
    Some(!matches!(state, b'Z' | b'X' | b'x') && expected.is_none_or(|start| actual == start))
}

#[cfg(unix)]
mod os {
    use super::{check, ProcessExitCheck};
    use std::io;

    #[cfg(target_os = "linux")]
    fn proc_stat(pid: u32) -> Option<(u8, String)> {
        // comm may contain spaces, parentheses, and bytes that are not UTF-8.
        let bytes = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let end = bytes.iter().rposition(|&b| b == b')')?;
        let mut fields = std::str::from_utf8(&bytes[end + 1..])
            .ok()?
            .split_ascii_whitespace();
        let state = fields.next()?.as_bytes()[0];
        let ticks = fields.nth(18)?;
        Some((state, ticks.to_owned()))
    }

    #[cfg(target_os = "linux")]
    pub fn marker(pid: u32) -> Option<String> {
        Some(proc_stat(pid)?.1)
    }

    #[cfg(target_os = "macos")]
    pub fn marker(pid: u32) -> Option<String> {
        use std::{
            process::{Command, Stdio},
            time::Duration,
        };
        use wait_timeout::ChildExt;
        let mut ps = Command::new("/bin/ps")
            .args(["-o", "lstart=", "-p", &pid.to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        match ps.wait_timeout(Duration::from_secs(5)) {
            Ok(Some(status)) if status.success() => {
                let output = ps.wait_with_output().ok()?;
                let start = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                (!start.is_empty()).then_some(start)
            }
            Ok(Some(_)) => None,
            _ => {
                let _ = ps.kill();
                let _ = ps.wait();
                None
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn marker(_pid: u32) -> Option<String> {
        None
    }

    fn signal(pid: u32, sig: libc::c_int) -> io::Result<()> {
        // Never cast a large stored PID to a negative process-group selector.
        let pid = libc::pid_t::try_from(pid)
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: pid is strictly positive and sig is 0, SIGTERM, or SIGKILL.
        if unsafe { libc::kill(pid, sig) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn alive(pid: u32, expected: Option<&str>) -> Option<bool> {
        if let Err(e) = signal(pid, 0) {
            return (e.raw_os_error() == Some(libc::ESRCH)).then_some(false);
        }
        #[cfg(target_os = "linux")]
        {
            super::linux_alive(proc_stat(pid), expected)
        }
        #[cfg(not(target_os = "linux"))]
        match expected {
            Some(start) => Some(marker(pid)? == start),
            None => Some(true),
        }
    }

    pub fn terminate(pid: u32, expected: Option<&str>) -> Result<(), ProcessExitCheck> {
        if let Some(start) = expected {
            let actual = marker(pid).ok_or_else(|| check(false, "start_marker_unverifiable"))?;
            if actual != start {
                return Err(check(true, "pid_reused_original_exited"));
            }
        }
        signal(pid, libc::SIGTERM).map_err(|e| match e.raw_os_error() {
            Some(libc::ESRCH) => check(true, "exited_before_signal"),
            _ => check(false, "signal_permission_denied"),
        })
    }

    pub fn force(pid: u32, expected: Option<&str>) -> Result<(), ProcessExitCheck> {
        match alive(pid, expected) {
            Some(false) => return Err(check(true, "exited")),
            None => return Err(check(false, "identity_unverifiable_before_sigkill")),
            Some(true) => {}
        }
        signal(pid, libc::SIGKILL).map_err(|e| match e.raw_os_error() {
            Some(libc::ESRCH) => check(true, "exited"),
            _ => check(false, "sigkill_permission_denied"),
        })
    }
}

pub fn get_process_start_marker(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    os::marker(pid)
}

/// `None` means the exact process cannot be verified. A reused PID is not the original process.
pub fn is_pid_alive(pid: u32, expected_start_marker: Option<&str>) -> Option<bool> {
    if pid == 0 {
        return Some(false);
    }
    os::alive(pid, expected_start_marker)
}

pub fn verify_process_exited(
    pid: Option<u32>,
    expected_start_marker: Option<&str>,
) -> ProcessExitCheck {
    let Some(pid) = pid else {
        return check(false, "pid_unrecorded");
    };
    match is_pid_alive(pid, expected_start_marker) {
        Some(false) => check(true, "exited"),
        Some(true) => check(false, "still_running"),
        None => check(false, "liveness_unverifiable"),
    }
}

/// Signal only a run-owned PID, then require independent exit evidence before releasing the writer.
pub fn terminate_single_pid(
    pid: u32,
    expected_start_marker: Option<&str>,
    grace_seconds: f64,
) -> ProcessExitCheck {
    match is_pid_alive(pid, expected_start_marker) {
        Some(false) => return check(true, "already_exited"),
        None => return check(false, "identity_unverifiable"),
        Some(true) => {}
    }
    if let Err(result) = os::terminate(pid, expected_start_marker) {
        return result;
    }
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < grace_seconds.max(0.1) {
        if is_pid_alive(pid, expected_start_marker) == Some(false) {
            return check(true, "terminated");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    #[cfg(unix)]
    {
        if let Err(result) = os::force(pid, expected_start_marker) {
            return result;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    verify_process_exited(Some(pid), expected_start_marker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use wait_timeout::ChildExt;

    #[test]
    fn linux_missing_proc_stat_holds_writer_but_death_and_reuse_release_it() {
        for expected in [None, Some("42")] {
            assert_eq!(linux_alive(None, expected), None);
            assert_eq!(linux_alive(Some((b'R', "42".into())), expected), Some(true));
            for state in [b'Z', b'X', b'x'] {
                assert_eq!(
                    linux_alive(Some((state, "42".into())), expected),
                    Some(false)
                );
            }
        }
        assert_eq!(
            linux_alive(Some((b'S', "43".into())), Some("42")),
            Some(false)
        );
    }

    #[test]
    fn live_child_liveness_marker_and_termination() {
        // Both utilities block on their input pipe until signalled or the parent closes it.
        let binary = if cfg!(windows) {
            "more.com"
        } else {
            "/bin/cat"
        };
        let mut child = Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let marker = get_process_start_marker(pid).expect("OS process creation marker");
        assert_eq!(is_pid_alive(pid, Some(&marker)), Some(true));
        assert_eq!(
            verify_process_exited(Some(pid), Some(&marker)),
            check(false, "still_running")
        );
        assert_eq!(is_pid_alive(pid, Some("wrong-marker-0")), Some(false));
        assert_eq!(
            terminate_single_pid(pid, Some("wrong-marker-0"), 0.1),
            check(true, "already_exited")
        );
        assert_eq!(is_pid_alive(pid, Some(&marker)), Some(true));
        // On macOS the kernel retains a zombie's creation time until it is reaped.
        let input = child.stdin.take().unwrap();
        let reaper = std::thread::spawn(move || {
            if child
                .wait_timeout(Duration::from_secs(5))
                .unwrap()
                .is_none()
            {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("child not terminated by fence");
            }
        });
        let result = terminate_single_pid(pid, Some(&marker), 3.0);
        reaper.join().unwrap();
        drop(input);
        assert!(result.confirmed_exited, "{}", result.reason);
        assert!(verify_process_exited(Some(pid), Some(&marker)).confirmed_exited);
        assert!(verify_process_exited(Some(pid), None).confirmed_exited);
    }

    #[test]
    fn unrecorded_pid_fails_closed_and_pid_zero_is_never_signalled() {
        assert_eq!(
            verify_process_exited(None, None),
            check(false, "pid_unrecorded")
        );
        assert_eq!(get_process_start_marker(0), None);
        assert_eq!(is_pid_alive(0, None), Some(false));
        assert_eq!(
            terminate_single_pid(0, None, 0.1),
            check(true, "already_exited")
        );
        #[cfg(unix)]
        assert_eq!(is_pid_alive(u32::MAX, None), None);
    }
}
