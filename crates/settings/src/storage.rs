//! The caller chooses an existing, trusted local directory and a fixed leaf.
//! Writers cooperate on the lock; a process able to edit that directory behind
//! our back is not fenced by a byte comparison. Never follow path redirects.
//! Each replacement keeps the original bytes in `<leaf>.bak-<random>`.

use anyhow::{ensure, Context, Result};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path};

const LIMIT: usize = 64 * 1024;

pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let (parent, name) = split(path)?;
    let Some(dir) = optional(Directory::pin(parent))? else {
        return Ok(None);
    };
    dir.read(name)
}

/// Only a single publisher may claim a missing user locator. No lock file,
/// backup, or replacement: simultaneous publishers must not redirect it.
pub fn create_private_receipt(path: &Path, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= LIMIT, "receipt exceeds 64 KiB");
    let (parent, name) = split(path)?;
    let dir = Directory::pin(parent)?;
    let staged = dir.stage(bytes)?;
    #[cfg(windows)]
    windows::require_private(&dir.open(staged.path.file_name().unwrap().to_str().unwrap())?)?;
    staged.publish(name, false)
}

pub fn read_private_receipt(path: &Path) -> Result<Option<Vec<u8>>> {
    let (parent, name) = split(path)?;
    let Some(dir) = optional(Directory::pin(parent))? else {
        return Ok(None);
    };
    let Some(file) = optional(dir.open(name))? else {
        return Ok(None);
    };
    #[cfg(windows)]
    windows::require_private(&file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let info = file.metadata()?;
        // SAFETY: geteuid has no preconditions.
        ensure!(
            info.uid() == unsafe { libc::geteuid() } && info.mode() & 0o077 == 0,
            "expected a private user-owned receipt"
        );
    }
    read_bounded(file).map(Some)
}

/// Hold shared locks through the last layer read. A read-only client must
/// not create a missing directory or Windows lock file. Cooperating writers
/// never remove either marker, so a final absence check also catches ABA.
#[derive(Default)]
pub(crate) struct ReadSet {
    held: Vec<File>,
    absent: Vec<std::path::PathBuf>,
}

fn reader_lock(path: &Path) -> Result<Option<File>> {
    let (parent, _name) = split(path)?;
    let Some(dir) = optional(Directory::pin(parent))? else {
        return Ok(None);
    };
    #[cfg(unix)]
    let file = dir.fd;
    #[cfg(windows)]
    let file = {
        let Some(file) = optional(dir.open(&format!("{_name}.lock")))? else {
            return Ok(None);
        };
        ensure!(checked_len(&file)? == 0, "occupied settings lock");
        file
    };
    file.try_lock_shared()?;
    Ok(Some(file))
}

impl ReadSet {
    pub fn read(&mut self, path: &Path) -> Result<Option<Vec<u8>>> {
        match reader_lock(path)? {
            Some(lock) => self.held.push(lock),
            None => self.absent.push(path.to_owned()),
        }
        read(path)
    }

    pub fn finish(mut self) -> Result<()> {
        for path in &self.absent {
            if let Some(lock) = reader_lock(path)? {
                self.held.push(lock);
                anyhow::bail!("settings changed during read");
            }
        }
        Ok(())
    }
}

pub(crate) struct Locked<'a> {
    pub path: &'a Path,
    dir: Directory<'a>,
    name: &'a str,
    #[cfg(windows)]
    _lock: File,
}

// A concurrent fork can retain the open file description until exec, even
// with O_CLOEXEC. End flock ownership here, not at the last descriptor close.
#[cfg(unix)]
impl Drop for ReadSet {
    fn drop(&mut self) {
        for file in &self.held {
            let _ = file.unlock();
        }
    }
}

#[cfg(unix)]
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        let _ = self.dir.fd.unlock();
    }
}

// Never wait while holding another scope: overlapping or aliased roots
// must fail closed rather than deadlock.
pub(crate) fn lock(path: &Path) -> Result<Locked<'_>> {
    let (parent, name) = split(path)?;
    let dir = Directory::pin(parent)?;
    #[cfg(unix)]
    dir.fd.try_lock()?;
    Ok(Locked {
        path,
        name,
        #[cfg(windows)]
        _lock: dir.lock(name)?,
        dir,
    })
}

impl Locked<'_> {
    pub fn replace(&self, expected: Option<&[u8]>, next: &[u8]) -> Result<()> {
        ensure!(next.len() <= LIMIT, "settings exceed 64 KiB");
        let dir = &self.dir;
        let name = self.name;
        ensure!(
            dir.read(name)?.as_deref() == expected,
            "stale settings preview"
        );
        if expected == Some(next) {
            return Ok(());
        }

        let staged = dir.stage(next)?;
        if let Some(old) = expected {
            let backup = dir.stage(old)?;
            let suffix = backup.path.file_name().unwrap().to_str().unwrap();
            let destination = format!("{name}.bak-{}", suffix.trim_start_matches('.'));
            backup.publish(&destination, false)?;
            // An editor may have saved during staging. Preserve its version too.
            ensure!(
                dir.read(name)?.as_deref() == expected,
                "stale settings preview"
            );
        }
        staged.publish(name, expected.is_some())
    }
}

fn optional<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn validate_path(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "settings path must be absolute");
    for component in path.components() {
        match component {
            Component::RootDir => continue,
            #[cfg(windows)]
            Component::Prefix(p) => {
                use std::path::Prefix;
                ensure!(
                    matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
                    "settings require a local drive"
                );
            }
            Component::Normal(part) => {
                let s = part.to_str().context("invalid settings path")?;
                let stem = s.split('.').next().unwrap().trim_end_matches(' ');
                let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
                    .iter()
                    .any(|n| stem.eq_ignore_ascii_case(n))
                    || stem.split_at_checked(3).is_some_and(|(prefix, digit)| {
                        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
                            && digit.chars().count() == 1
                            && "0123456789¹²³".contains(digit)
                    });
                ensure!(
                    !device
                        && !s.ends_with([' ', '.'])
                        && !s.contains(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c)),
                    "unsafe settings path component"
                );
            }
            _ => anyhow::bail!("invalid settings path component"),
        }
    }
    Ok(())
}

pub(crate) fn check_directory(path: &Path) -> Result<()> {
    validate_path(path)?;
    Directory::pin(path)?;
    Ok(())
}

pub fn open_regular(path: &Path) -> Result<File> {
    let (parent, name) = split(path)?;
    let file = Directory::pin(parent)?.open(name)?;
    checked_len(&file)?;
    Ok(file)
}

fn split(path: &Path) -> Result<(&Path, &str)> {
    validate_path(path)?;
    let name = path.file_name().context("missing settings filename")?;
    ensure!(
        path.as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes()),
        "invalid settings filename"
    );
    Ok((path.parent().unwrap(), name.to_str().unwrap()))
}

struct Directory<'a> {
    path: &'a Path,
    #[cfg(unix)]
    fd: File,
    #[cfg(windows)]
    _parents: Vec<File>,
}

struct Staged<'a> {
    dir: &'a Directory<'a>,
    path: tempfile::TempPath,
    #[cfg(unix)]
    published: bool,
}

fn read_bounded(file: File) -> Result<Vec<u8>> {
    let len = checked_len(&file)?;
    ensure!(len <= LIMIT as u64, "settings exceed 64 KiB");
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT, "settings exceed 64 KiB");
    Ok(bytes)
}

impl Directory<'_> {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        optional(self.open(name))?.map(read_bounded).transpose()
    }

    fn stage(&self, bytes: &[u8]) -> Result<Staged<'_>> {
        let temp = tempfile::Builder::new()
            .prefix(".")
            .rand_bytes(16)
            // Unix cleanup must use the pinned fd, not the original pathname.
            .disable_cleanup(cfg!(unix))
            .make_in(self.path, |path| self.create(path))?;
        let (file, path) = temp.into_parts();
        let staged = Staged {
            dir: self,
            path,
            #[cfg(unix)]
            published: false,
        };
        // Close the exclusive handle before path cleanup, including on error.
        let mut file = file;
        #[cfg(windows)]
        private(&file)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(staged)
    }
}

#[cfg(unix)]
use unix::checked_len;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

    pub(super) fn checked_len(file: &File) -> Result<u64> {
        let meta = file.metadata()?;
        ensure!(meta.is_file() && meta.nlink() == 1, "unsafe settings file");
        Ok(meta.len())
    }

    fn open_at(dir: &File, name: &CStr, flags: i32) -> io::Result<File> {
        // SAFETY: one validated component relative to a live directory fd.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a fresh owned descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    impl<'a> Directory<'a> {
        pub(super) fn pin(path: &'a Path) -> io::Result<Self> {
            let mut fd = File::open("/")?;
            for component in path.components().skip(1) {
                let part = CString::new(component.as_os_str().as_bytes())?;
                fd = open_at(&fd, &part, libc::O_RDONLY | libc::O_DIRECTORY)?;
            }
            Ok(Self { path, fd })
        }

        pub(super) fn open(&self, name: &str) -> io::Result<File> {
            let name = CString::new(name)?;
            let mut stat = std::mem::MaybeUninit::uninit();
            // SAFETY: inspect the leaf without opening a device or following links.
            let rc = unsafe {
                libc::fstatat(
                    self.fd.as_raw_fd(),
                    name.as_ptr(),
                    stat.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            if rc != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: fstatat succeeded; checked_len rechecks the opened handle.
            if unsafe { stat.assume_init() }.st_mode & libc::S_IFMT != libc::S_IFREG {
                return Err(io::Error::other("unsafe settings file"));
            }
            open_at(&self.fd, &name, libc::O_RDONLY)
        }

        pub(super) fn create(&self, path: &Path) -> io::Result<File> {
            open_at(
                &self.fd,
                &CString::new(path.file_name().unwrap().as_bytes())?,
                libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY,
            )
        }
    }

    impl Staged<'_> {
        fn name(&self) -> CString {
            CString::new(self.path.file_name().unwrap().as_bytes()).unwrap()
        }

        pub(super) fn publish(mut self, name: &str, overwrite: bool) -> Result<()> {
            let original = self.dir.fd.metadata()?;
            let current = Directory::pin(self.dir.path)?.fd.metadata()?;
            ensure!(
                (original.dev(), original.ino()) == (current.dev(), current.ino()),
                "settings directory changed"
            );
            let fd = self.dir.fd.as_raw_fd();
            let from = self.name();
            let to = CString::new(name)?;
            // SAFETY: the fd stays pinned; both names are live, single components.
            let rc = unsafe {
                if overwrite {
                    libc::renameat(fd, from.as_ptr(), fd, to.as_ptr())
                } else {
                    #[cfg(target_os = "linux")]
                    {
                        libc::syscall(
                            libc::SYS_renameat2,
                            fd,
                            from.as_ptr(),
                            fd,
                            to.as_ptr(),
                            libc::RENAME_NOREPLACE,
                        ) as i32
                    }
                    #[cfg(target_os = "macos")]
                    {
                        libc::renameatx_np(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_EXCL)
                    }
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    anyhow::bail!("atomic no-replace unavailable")
                }
            };
            if rc != 0 {
                return Err(io::Error::last_os_error().into());
            }
            self.published = true;
            Ok(())
        }
    }

    impl Drop for Staged<'_> {
        fn drop(&mut self) {
            if !self.published {
                // SAFETY: only our own unpublished leaf in the original directory.
                unsafe { libc::unlinkat(self.dir.fd.as_raw_fd(), self.name().as_ptr(), 0) };
            }
        }
    }
}

#[cfg(windows)]
use windows::{checked_len, private};

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorA, GetSecurityInfo, SetSecurityInfo,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::Storage::FileSystem::*;

    fn info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: live handle and output buffer.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("refusing settings reparse point"));
        }
        Ok(info)
    }

    pub(super) fn checked_len(file: &File) -> Result<u64> {
        let info = info(file)?;
        // SAFETY: borrow the live file handle.
        let kind = unsafe { GetFileType(file.as_raw_handle()) };
        ensure!(
            kind == FILE_TYPE_DISK
                && info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
                && info.nNumberOfLinks == 1,
            "unsafe settings file"
        );
        Ok((u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow))
    }

    impl<'a> Directory<'a> {
        pub(super) fn pin(path: &'a Path) -> io::Result<Self> {
            let mut parents = Vec::new();
            for node in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
                // No FILE_SHARE_DELETE: keep every checked ancestor in place.
                let dir = File::options()
                    .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                    .open(node)?;
                if info(&dir)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
                    return Err(io::Error::other("not a settings directory"));
                }
                parents.push(dir);
            }
            Ok(Self {
                path,
                _parents: parents,
            })
        }

        pub(super) fn lock(&self, name: &str) -> Result<File> {
            // A stable sibling survives replacement, including first creation.
            let lock = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.path.join(format!("{name}.lock")))?;
            ensure!(checked_len(&lock)? == 0, "occupied settings lock");
            lock.try_lock()?;
            Ok(lock)
        }

        pub(super) fn open(&self, name: &str) -> io::Result<File> {
            File::options()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .open(self.path.join(name))
        }

        pub(super) fn create(&self, path: &Path) -> io::Result<File> {
            File::options()
                .create_new(true)
                .write(true)
                .access_mode(FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES | WRITE_DAC | WRITE_OWNER)
                .share_mode(0)
                .open(path)
        }
    }

    // TokenUser includes a pointer into its own buffer, so keep it in the caller.
    fn current_user(user: &mut [usize; 32]) -> io::Result<&TOKEN_USER> {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut raw = null_mut();
        // SAFETY: token is an owned output handle, wrapped immediately on success.
        let token = unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) == 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(raw)
        };
        let mut size = 0;
        // SAFETY: pointer-aligned space for TOKEN_USER and a maximum-sized SID.
        unsafe {
            if GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                user.as_mut_ptr().cast(),
                std::mem::size_of_val(user) as u32,
                &mut size,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(&*user.as_ptr().cast::<TOKEN_USER>())
        }
    }

    // Accept only the protected, single OWNER RIGHTS grant made by private().
    // Checking the descriptor on the opened file also binds it to the bytes read.
    pub(super) fn require_private(file: &File) -> Result<()> {
        let mut buffer = [0usize; 32];
        let user = current_user(&mut buffer)?;
        let (mut owner, mut acl, mut descriptor) = (null_mut(), null_mut(), null_mut());
        // SAFETY: buffers and handles remain live; Windows validates the descriptor.
        // All borrowed security pointers expire at LocalFree.
        unsafe {
            let error = GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut acl,
                null_mut(),
                &mut descriptor,
            );
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error as i32).into());
            }
            let mut ace = null_mut();
            let (mut control, mut revision) = (0, 0);
            let private = !owner.is_null()
                && EqualSid(owner, user.User.Sid) != 0
                && GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) != 0
                && control & SE_DACL_PROTECTED != 0
                && !acl.is_null() && (*acl).AceCount == 1
                && GetAce(acl, 0, &mut ace) != 0
                && (*ace.cast::<ACE_HEADER>()).AceType == 0 // ACCESS_ALLOWED_ACE_TYPE
                && (*ace.cast::<ACE_HEADER>()).AceFlags == 0
                && (*ace.cast::<ACCESS_ALLOWED_ACE>()).Mask == FILE_ALL_ACCESS
                && IsWellKnownSid(
                    std::ptr::addr_of_mut!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast(),
                    WinCreatorOwnerRightsSid,
                ) != 0;
            LocalFree(descriptor);
            ensure!(private, "expected a private user-owned receipt");
        }
        Ok(())
    }

    pub(super) fn private(file: &File) -> io::Result<()> {
        const FILE_PERSISTENT_ACLS: u32 = 8;
        let mut flags = 0;
        // SAFETY: the file and flags stay live; all other outputs are optional.
        if unsafe {
            GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                &mut flags,
                null_mut(),
                0,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if flags & FILE_PERSISTENT_ACLS == 0 {
            return Err(io::Error::other("settings require persistent ACLs"));
        }
        // Elevated tokens can default to Administrators. Set the user and protected
        // OWNER RIGHTS grant together on the exclusive handle before writing bytes.
        let mut buffer = [0usize; 32];
        let user = current_user(&mut buffer)?;
        let (mut descriptor, mut acl) = (null_mut(), null_mut());
        let (mut present, mut defaulted) = (0, 0);
        // SAFETY: the SID and the ACL borrowed from the descriptor outlive SetSecurityInfo.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorA(
                c"D:P(A;;FA;;;OW)".as_ptr().cast(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let ok = GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted);
            let result = if ok == 0 {
                Err(io::Error::last_os_error())
            } else if present == 0 || acl.is_null() {
                Err(io::Error::other("missing private DACL"))
            } else {
                let error = SetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION
                        | DACL_SECURITY_INFORMATION
                        | PROTECTED_DACL_SECURITY_INFORMATION,
                    user.User.Sid,
                    null_mut(),
                    acl,
                    null_mut(),
                );
                match error {
                    0 => Ok(()),
                    code => Err(io::Error::from_raw_os_error(code as i32)),
                }
            };
            LocalFree(descriptor);
            result
        }
    }

    impl Staged<'_> {
        pub(super) fn publish(self, name: &str, overwrite: bool) -> Result<()> {
            let path = self.dir.path.join(name);
            if overwrite {
                self.path.persist(path)
            } else {
                self.path.persist_noclobber(path)
            }
            .map_err(|e| e.error)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Barrier;

    fn replace(path: &Path, expected: Option<&[u8]>, next: &[u8]) -> Result<()> {
        lock(path)?.replace(expected, next)
    }

    fn backups(dir: &Path) -> Vec<Vec<u8>> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("config.json.bak-")
            })
            .map(|path| read(&path).unwrap().unwrap())
            .collect()
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let root = temp.path().canonicalize().unwrap();
        #[cfg(windows)]
        let root = std::path::absolute(temp.path()).unwrap();
        (temp, root)
    }

    #[test]
    fn missing_and_unsafe_reads_do_not_create_state() {
        let (_temp, root) = fixture();
        assert_eq!(read(&root.join("config.json")).unwrap(), None);
        assert_eq!(read(&root.join("missing/config.json")).unwrap(), None);
        assert!(read(Path::new("config.json")).is_err());
        for name in [
            "../escape",
            "NUL.json",
            "com¹.txt",
            "file:stream",
            "foo.",
            "bad ",
        ] {
            let path = root.join(name);
            assert!(read(&path).is_err(), "{path:?}");
            assert!(replace(&path, None, b"no").is_err(), "{path:?}");
        }
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    }

    #[test]
    fn stale_or_oversized_saves_preserve_the_original() {
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        let mut bytes = vec![0xff; LIMIT];
        replace(&path, None, &bytes).unwrap();
        assert_eq!(read(&path).unwrap().unwrap(), bytes);
        assert!(replace(&path, None, b"lost").is_err());
        assert!(replace(&path, Some(b"stale"), b"lost").is_err());
        bytes.push(0);
        assert!(replace(&path, Some(&bytes[..LIMIT]), &bytes).is_err());
        assert_eq!(fs::read(&path).unwrap(), &bytes[..LIMIT]);
        fs::write(&path, &bytes).unwrap();
        assert!(read(&path).is_err());
        assert!(replace(&path, Some(&bytes), b"lost").is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert!(backups(&root).is_empty());
    }

    #[test]
    fn backup_bytes_are_private_and_never_clobbered() {
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        let original = b"\xef\xbb\xbf\n\0\xff";
        fs::write(&path, original).unwrap();
        fs::write(root.join("config.json.bak-existing"), b"unrelated").unwrap();
        replace(&path, Some(original), b"second").unwrap();
        replace(&path, Some(b"second"), b"third").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"third");
        let mut saved = backups(&root);
        saved.sort();
        assert_eq!(saved, [b"second".as_slice(), b"unrelated", original]);
        for entry in fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == "config.json.bak-existing" {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(entry.metadata().unwrap().permissions().mode() & 0o077, 0);
            }
            #[cfg(windows)]
            if entry.file_name() != "config.json.lock" {
                windows::require_private(&File::open(entry.path()).unwrap()).unwrap();
            }
        }
    }

    #[test]
    fn rejects_hardlinks_and_non_files() {
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        let outside = root.join("outside");
        fs::write(&outside, b"original").unwrap();
        fs::hard_link(&outside, &path).unwrap();
        assert!(read(&path).is_err());
        assert!(replace(&path, Some(b"original"), b"overwrite").is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"original");
        let folder = root.join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(read(&folder).is_err());
        assert!(replace(&folder, None, b"no").is_err());
        assert!(backups(&root).is_empty());
    }

    #[test]
    fn rejects_redirecting_ancestors() {
        let (_temp, root) = fixture();
        let real = root.join("real");
        let link = root.join("link");
        fs::create_dir(&real).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(windows)]
        {
            let result = std::process::Command::new("cmd")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(_temp.path().join("link"))
                .arg(_temp.path().join("real"))
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        }
        assert!(read(&link).is_err());
        assert!(replace(&link, None, b"no").is_err());
        let path = link.join("config.json");
        assert!(read(&path).is_err());
        assert!(replace(&path, None, b"no").is_err());
        assert_eq!(fs::read_dir(real).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_dangling_links_and_changed_parents() {
        let (_temp, root) = fixture();
        let leaf = root.join("config.json");
        std::os::unix::fs::symlink(root.join("missing"), &leaf).unwrap();
        assert!(read(&leaf).is_err());
        assert!(replace(&leaf, None, b"no").is_err());
        let parent = root.join("parent");
        fs::create_dir(&parent).unwrap();
        let dir = Directory::pin(&parent).unwrap();
        let staged = dir.stage(b"no").unwrap();
        let moved = root.join("moved");
        fs::rename(&parent, &moved).unwrap();
        std::os::unix::fs::symlink(&root, &parent).unwrap();
        assert!(staged.publish("new", false).is_err());
        assert_eq!(fs::read_dir(moved).unwrap().count(), 0);
        assert!(!root.join("new").exists());
    }

    #[cfg(windows)]
    #[test]
    fn parent_cannot_be_redirected_during_publication() {
        let (_temp, root) = fixture();
        let parent = root.join("parent");
        let moved = root.join("moved");
        fs::create_dir(&parent).unwrap();
        let dir = Directory::pin(&parent).unwrap();
        assert!(fs::rename(&parent, &moved).is_err());
        drop(dir);
        fs::rename(&parent, &moved).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn occupied_lock_and_denied_rename_preserve_original() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        let lock = root.join("config.json.lock");
        fs::write(&path, b"old").unwrap();
        let unrelated = root.join("unrelated");
        fs::write(&unrelated, []).unwrap();
        fs::hard_link(&unrelated, &lock).unwrap();
        assert!(replace(&path, Some(b"old"), b"lost").is_err());
        fs::remove_file(lock).unwrap();
        let _reader = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        assert!(replace(&path, Some(b"old"), b"lost").is_err());
        assert_eq!(fs::read(path).unwrap(), b"old");
        assert_eq!(backups(&root), [b"old".as_slice()]);
    }

    #[test]
    fn late_occupant_survives_failed_publication() {
        let (_temp, root) = fixture();
        let dir = Directory::pin(&root).unwrap();
        let staged = dir.stage(b"lost").unwrap();
        let path = root.join("occupied");
        fs::write(&path, b"original").unwrap();
        assert!(staged.publish("occupied", false).is_err());
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }

    #[test]
    fn interrupted_read_cannot_lose_a_gate_transferred_between_scopes() {
        use crate::{Document, Roots, Scope, Snapshot, WriteAccess};
        let (_g, global) = fixture();
        let (_p, project) = fixture();
        let (_h, host) = fixture();
        let personal = global.join("config.json");
        let shared = project.join(".chaldea-settings.json");
        let extra = br#"{"version":1,"required_gates":["security"]}"#;
        fs::write(&shared, extra).unwrap();
        let roots = Roots {
            global: &global,
            project: Some(&project),
            host: &host,
        };
        let session = Document::empty(Scope::Session);
        let access = WriteAccess {
            authorized_control: true,
            reviewer: false,
            trusted_target: true,
            confirmed: true,
            coordinated_writers: true,
        };
        let mut reading = ReadSet::default();
        assert_eq!(reading.read(&personal).unwrap(), None);
        let original = Snapshot::load(roots).unwrap();
        let add = original
            .preview(
                &session,
                Scope::Global,
                "required_gates",
                Some(serde_json::json!(["security"])),
            )
            .unwrap();
        // Unix pins the existing directory. Windows has no marker until the
        // first write, so allow the complete transfer and reject the torn read.
        #[cfg(unix)]
        {
            assert!(add.save(access, &session).is_err());
            assert_eq!(
                reading.read(&shared).unwrap().as_deref(),
                Some(extra.as_slice())
            );
            reading.finish().unwrap();
        }
        #[cfg(windows)]
        {
            assert!(add.save(access, &session).unwrap());
            let updated = Snapshot::load(roots).unwrap();
            let reset = updated
                .preview(&session, Scope::Project, "required_gates", None)
                .unwrap();
            assert!(reset.save(access, &session).unwrap());
            let bytes = reading.read(&shared).unwrap().unwrap();
            assert_eq!(
                Document::parse(Scope::Project, &bytes)
                    .unwrap()
                    .get("required_gates"),
                None
            );
            assert!(reading.finish().is_err());
        }
        let actual = Snapshot::load(roots).unwrap().effective(&session).unwrap();
        assert!(actual["required_gates"]
            .value
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("security")));
        let _writer = lock(&personal).unwrap();
        assert!(Snapshot::load(roots).is_err());
    }

    #[test]
    fn held_contributor_lock_blocks_another_scope_and_late_edit_is_preserved() {
        use crate::{Document, Roots, Scope, Snapshot, WriteAccess};
        let (_g, global) = fixture();
        let (_p, project) = fixture();
        let (_h, host) = fixture();
        let path = global.join("config.json");
        fs::write(&path, br#"{"version":1,"mode":"auto"}"#).unwrap();
        let target = project.join(".chaldea-settings.json");
        let old = br#"{"version":1,"mode":"off"}"#;
        fs::write(&target, old).unwrap();
        let snapshot = Snapshot::load(Roots {
            global: &global,
            project: Some(&project),
            host: &host,
        })
        .unwrap();
        let session = Document::empty(Scope::Session);
        let reset = || {
            snapshot
                .preview(&session, Scope::Project, "mode", None)
                .unwrap()
        };
        let access = WriteAccess {
            authorized_control: true,
            reviewer: false,
            trusted_target: true,
            confirmed: true,
            coordinated_writers: true,
        };
        let writer = lock(&path).unwrap();
        assert!(reset().save(access, &session).is_err());
        let late = br#"{"version":1,"mode":"manual"}"#;
        writer
            .replace(Some(br#"{"version":1,"mode":"auto"}"#), late)
            .unwrap();
        drop(writer);
        assert!(reset().save(access, &session).is_err());
        assert_eq!(fs::read(path).unwrap(), late);
        assert_eq!(fs::read(target).unwrap(), old);
    }

    #[cfg(unix)]
    #[test]
    fn inherited_descriptors_do_not_extend_reader_or_writer_exclusion() {
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        let mut reads = ReadSet::default();
        assert_eq!(reads.read(&path).unwrap(), None);
        // dup and fork share the same open file description.
        let inherited_reader = reads.held[0].try_clone().unwrap();
        assert!(lock(&path).is_err());
        reads.finish().unwrap();

        let writer = lock(&path).unwrap();
        let inherited_writer = writer.dir.fd.try_clone().unwrap();
        writer.replace(None, b"first").unwrap();
        assert!(lock(&path).is_err());
        drop(writer);

        replace(&path, Some(b"first"), b"next").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"next");
        drop((inherited_reader, inherited_writer));
    }

    #[test]
    fn only_one_writer_can_commit_the_same_snapshot() {
        let (_temp, root) = fixture();
        let path = root.join("config.json");
        for expected in [None, Some(b"existing".as_slice())] {
            if let Some(old) = expected {
                fs::write(&path, old).unwrap();
            }
            let start = Barrier::new(2);
            let save = |next: &[u8]| {
                start.wait();
                replace(&path, expected, next)
            };
            let winner = std::thread::scope(|s| {
                let first = s.spawn(|| save(b"one"));
                let second = save(b"two");
                match (first.join().unwrap(), second) {
                    (Ok(()), Err(_)) => b"one",
                    (Err(_), Ok(())) => b"two",
                    other => panic!("expected one successful writer: {other:?}"),
                }
            });
            assert_eq!(fs::read(&path).unwrap(), winner);
            assert_eq!(backups(&root), expected.into_iter().collect::<Vec<_>>());
        }
    }
}
