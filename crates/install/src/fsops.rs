use anyhow::{ensure, Context, Result};
use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

pub fn home() -> Result<PathBuf> {
    #[cfg(test)]
    crate::tests::inject(crate::tests::Event::Home)?;
    std::env::home_dir().context("Could not determine home directory.")
}

#[cfg(unix)]
fn named_home(name: &str) -> Result<PathBuf> {
    use std::ffi::{CStr, CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    let account = CString::new(name)?;
    let mut buffer = vec![0u8; 4096];
    loop {
        let mut entry = std::mem::MaybeUninit::uninit();
        let mut found = std::ptr::null_mut();
        // SAFETY: getpwnam_r fills entry and its backing buffer, both live through the copy.
        let code = unsafe {
            libc::getpwnam_r(
                account.as_ptr(),
                entry.as_mut_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut found,
            )
        };
        if code == libc::ERANGE {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        ensure!(
            code == 0 && !found.is_null(),
            "Could not determine home directory for {name}."
        );
        // SAFETY: a successful lookup initializes the entry and its string fields.
        let home = unsafe { (*found).pw_dir };
        ensure!(
            !home.is_null(),
            "Could not determine home directory for {name}."
        );
        // SAFETY: pw_dir points into buffer, still live until the path has been copied.
        let directory = unsafe { CStr::from_ptr(home) };
        return Ok(PathBuf::from(OsStr::from_bytes(directory.to_bytes())));
    }
}

#[cfg(windows)]
fn named_home(name: &str) -> Result<PathBuf> {
    let directory = home()?;
    let user = std::env::var_os("USERNAME").context("Could not determine username.")?;
    if user == name {
        return Ok(directory);
    }
    ensure!(
        directory.file_name() == Some(user.as_os_str()),
        "Could not determine home directory for {name}."
    );
    Ok(directory.with_file_name(name))
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    let expanded;
    let mut parts = path.components();
    let path = if let Some(name) = parts
        .next()
        .and_then(|part| part.as_os_str().to_str())
        .and_then(|part| part.strip_prefix('~'))
    {
        let directory = if name.is_empty() {
            home()?
        } else {
            named_home(name)?
        };
        expanded = directory.join(parts.as_path());
        &expanded
    } else {
        path
    };
    // Lexical normalization only: canonicalize would follow an untrusted parent.
    let mut normalized = PathBuf::new();
    for component in std::path::absolute(if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    })?
    .components()
    {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => (),
            other => normalized.push(other),
        }
    }
    Ok(normalized)
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(unix)]
fn directory_id(path: &Path) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let info = fs::symlink_metadata(path)?;
    Ok((info.dev(), info.ino()))
}

#[cfg(windows)]
fn directory_id(path: &Path) -> Result<(u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let handle = File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the directory handle and output buffer live through the call.
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok((
        info.dwVolumeSerialNumber.into(),
        u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
    ))
}

pub fn same_directory(a: &Path, b: &Path) -> Result<bool> {
    Ok(a == b
        || (inspect(a)?.is_some() && inspect(b)?.is_some() && directory_id(a)? == directory_id(b)?))
}

// Compare physical ancestors, including aliases on case-insensitive filesystems.
// An absent skill root can still be a descendant of an existing package.
pub fn contains_directory(root: &Path, child: &Path) -> Result<bool> {
    if inspect(root)?.is_none() {
        return Ok(false);
    }
    let id = directory_id(root)?;
    for parent in child.ancestors() {
        if inspect(parent)?.is_some() && directory_id(parent)? == id {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
pub(super) fn reparse_tag(path: &Path, info: &Metadata) -> io::Result<Option<u32>> {
    use std::os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    };
    use windows_sys::Win32::Storage::FileSystem::*;
    if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return Ok(None);
    }
    let handle = File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the handle is live and the output buffer matches FileAttributeTagInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileAttributeTagInfo,
            (&mut tag as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of_val(&tag) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(Some(tag.ReparseTag))
}

pub fn inspect(path: &Path) -> Result<Option<Metadata>> {
    // Even lstat of a child traverses its parents. Refuse redirects from the root down.
    for node in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let info = match fs::symlink_metadata(node) {
            Ok(info) => info,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| node.display().to_string()),
        };
        #[cfg(windows)]
        let tag = reparse_tag(node, &info)?;
        #[cfg(not(windows))]
        let tag: Option<u32> = None;
        #[cfg(test)]
        let tag = {
            let mut tag = tag;
            crate::tests::inject(crate::tests::Event::Inspect(node, &mut tag))?;
            tag
        };
        ensure!(
            !info.is_symlink() && !tag.is_some_and(|t| t == 0 || t & 0x2000_0000 != 0),
            "Refusing symlink or redirecting reparse-point traversal: {}",
            node.display()
        );
        if node == path {
            return Ok(Some(info));
        }
        ensure!(
            info.is_dir(),
            "Parent path is not a directory: {}",
            node.display()
        );
    }
    Ok(None)
}

pub fn read_file(path: &Path) -> Result<Option<Vec<u8>>> {
    let Some(info) = inspect(path)? else {
        return Ok(None);
    };
    ensure!(info.is_file(), "Not a regular file: {}", path.display());
    Ok(Some(
        fs::read(path).with_context(|| path.display().to_string())?,
    ))
}

fn stage_file(
    path: &Path,
    bytes: &[u8],
    permissions: Option<&Permissions>,
) -> Result<tempfile::NamedTempFile> {
    inspect(path)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".chaldea-")
        .tempfile_in(path.parent().unwrap())?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    if let Some(mode) = permissions {
        temp.as_file().set_permissions(mode.clone())?;
    }
    #[cfg(unix)]
    if permissions.is_none() {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(Permissions::from_mode(0o644))?;
    }
    #[cfg(test)]
    crate::tests::inject(crate::tests::Event::Replace(path))?;
    Ok(temp)
}

pub fn update_if_unchanged(
    path: &Path,
    expected: Option<&[u8]>,
    data: Option<&[u8]>,
    permissions: Option<&Permissions>,
    pinned: Option<&PinnedDir>,
) -> Result<bool> {
    if let Some(root) = pinned {
        root.check()?;
    }
    let temp = data
        .map(|bytes| stage_file(path, bytes, permissions))
        .transpose()?;
    #[cfg(test)]
    if temp.is_none() {
        crate::tests::inject(crate::tests::Event::Remove(path))?;
    }

    // Recheck after staging or backup. Only an exclusive publish can enforce absence.
    if let Some(root) = pinned {
        root.check()?;
    }
    match temp {
        Some(temp) if expected.is_none() => {
            let parent = path.parent().unwrap();
            ensure!(
                inspect(parent)?.is_some_and(|info| info.is_dir()),
                "Missing installation directory: {}",
                parent.display()
            );
            if let Err(e) = temp.persist_noclobber(path) {
                if e.error.kind() == io::ErrorKind::AlreadyExists {
                    return Ok(false);
                }
                return Err(e.error.into());
            }
        }
        _ if read_file(path)?.as_deref() != expected => return Ok(false),
        Some(temp) => {
            temp.persist(path).map_err(|e| e.error)?;
        }
        None => fs::remove_file(path)?,
    }
    Ok(true)
}

pub fn backup_file(path: &Path, data: &[u8], mode: &Permissions, mtime: SystemTime) -> Result<()> {
    ensure!(
        inspect(path)?.is_none(),
        "Backup destination became occupied: {}",
        path.display()
    );
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.create_new(true).write(true).open(path)?;
    write_snapshot(&mut file, data, mode, mtime)
}

fn write_snapshot(
    file: &mut File,
    data: &[u8],
    mode: &Permissions,
    mtime: SystemTime,
) -> Result<()> {
    file.write_all(data)?;
    file.set_modified(mtime)?;
    file.set_permissions(mode.clone())?;
    Ok(())
}

pub fn set_directory_metadata(path: &Path, mode: &Permissions, mtime: SystemTime) -> Result<()> {
    inspect(path)?;
    #[cfg(windows)]
    let dir = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        };
        File::options()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?
    };
    #[cfg(not(windows))]
    let dir = File::open(path)?;
    dir.set_modified(mtime)?;
    fs::set_permissions(path, mode.clone())?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_at(dir: libc::c_int, from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings remain live. Never fall back to an overwriting rename.
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            dir,
            from.as_ptr(),
            dir,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_os = "macos")]
    let result =
        unsafe { libc::renameatx_np(dir, from.as_ptr(), dir, to.as_ptr(), libc::RENAME_EXCL) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    rename_at(libc::AT_FDCWD, from, to)
}

// Keep the same directory pinned through backup validation and restoration.
pub struct PinnedDir {
    pub path: PathBuf,
    #[cfg(windows)]
    id: (u64, u64),
    #[cfg(unix)]
    dir: File,
    #[cfg(windows)]
    _parents: Vec<File>,
}

impl PinnedDir {
    pub fn pin(parent: &Path) -> Result<Self> {
        Self::open(parent, None)
    }

    pub fn child(&self, relative: &Path) -> Result<Self> {
        self.check()?;
        Self::open(&self.path.join(relative), Some(self))
    }

    fn open(parent: &Path, root: Option<&Self>) -> Result<Self> {
        inspect(parent)?;
        #[cfg(unix)]
        {
            use std::os::{
                fd::{AsRawFd, FromRawFd},
                unix::ffi::OsStrExt,
            };
            let (mut dir, suffix) = match root {
                Some(root) => (root.dir.try_clone()?, parent.strip_prefix(&root.path)?),
                None => (File::open("/")?, parent),
            };
            for component in suffix.components() {
                if component == Component::RootDir {
                    continue;
                }
                ensure!(
                    matches!(component, Component::Normal(_)),
                    "Invalid pinned directory"
                );
                let name = std::ffi::CString::new(component.as_os_str().as_bytes())?;
                // SAFETY: one relative name, a live parent fd, and a fresh owned fd on success.
                let fd = unsafe {
                    libc::openat(
                        dir.as_raw_fd(),
                        name.as_ptr(),
                        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    )
                };
                if fd < 0 {
                    return Err(io::Error::last_os_error().into());
                }
                // SAFETY: openat transferred ownership of this new descriptor.
                dir = unsafe { File::from_raw_fd(fd) };
            }
            let pinned = Self {
                dir,
                path: parent.to_owned(),
            };
            pinned.check()?;
            Ok(pinned)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::*;
            let mut parents = Vec::new();
            for node in parent.ancestors().collect::<Vec<_>>().into_iter().rev() {
                // Omit FILE_SHARE_DELETE so a checked component cannot be swapped.
                parents.push(
                    File::options()
                        .access_mode(0)
                        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                        .open(node)?,
                );
                ensure!(
                    inspect(node)?.is_some_and(|m| m.is_dir()),
                    "Missing pinned directory"
                );
            }
            if let Some(root) = root {
                root.check()?;
            }
            Ok(Self {
                path: parent.to_owned(),
                id: directory_id(parent)?,
                _parents: parents,
            })
        }
    }

    pub fn check(&self) -> Result<()> {
        inspect(&self.path)?;
        #[cfg(unix)]
        let id = {
            use std::os::unix::fs::MetadataExt;
            let m = self.dir.metadata()?;
            (m.dev(), m.ino())
        };
        #[cfg(windows)]
        let id = self.id;
        ensure!(
            directory_id(&self.path)? == id,
            "Pinned directory changed: {}",
            self.path.display()
        );
        Ok(())
    }

    #[cfg(unix)]
    fn open_file(&self, path: &Path, flags: libc::c_int) -> Result<File> {
        use std::os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        };
        let name = std::ffi::CString::new(path.file_name().unwrap().as_bytes())?;
        // SAFETY: use a single leaf relative to the live pinned directory.
        let fd = unsafe {
            libc::openat(
                self.dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: this descriptor was just returned by openat.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub fn read(&self, path: &Path) -> Result<Vec<u8>> {
        ensure!(
            path.parent() == Some(self.path.as_path()),
            "Invalid retirement parent"
        );
        self.check()?;
        #[cfg(unix)]
        {
            use std::io::Read;
            let mut file = self.open_file(path, libc::O_RDONLY)?;
            ensure!(
                file.metadata()?.is_file(),
                "Not a regular retirement file: {}",
                path.display()
            );
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(bytes)
        }
        #[cfg(windows)]
        read_file(path)?.context("Retirement file disappeared")
    }

    pub fn restore(
        &self,
        path: &Path,
        data: &[u8],
        mode: &Permissions,
        mtime: SystemTime,
    ) -> Result<()> {
        #[cfg(unix)]
        {
            let mut file = self.open_file(path, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
            write_snapshot(&mut file, data, mode, mtime)
        }
        #[cfg(windows)]
        {
            self.check()?;
            backup_file(path, data, mode, mtime)
        }
    }

    pub fn lock(&self, path: &Path, acquire: bool) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
            let name = std::ffi::CString::new(path.file_name().unwrap().as_bytes())?;
            // SAFETY: operate on the constant lock leaf under the original root, even after a rename.
            let rc = unsafe {
                if acquire {
                    libc::mkdirat(self.dir.as_raw_fd(), name.as_ptr(), 0o700)
                } else {
                    libc::unlinkat(self.dir.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR)
                }
            };
            if rc != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            self.check().map_err(io::Error::other)?;
            if acquire {
                fs::create_dir(path)
            } else {
                fs::remove_dir(path)
            }
        }
    }

    pub fn capture(&self, from: &Path, to: &Path) -> Result<()> {
        #[cfg(test)]
        crate::tests::inject(crate::tests::Event::BeforeMove(to))?;
        inspect(from)?;
        ensure!(
            inspect(to)?.is_none(),
            "Backup destination occupied: {}",
            to.display()
        );
        self.check()?;
        self.rename(from, to)
    }

    pub fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        ensure!(
            from.parent() == Some(self.path.as_path()) && from.parent() == to.parent(),
            "Retirement requires sibling paths"
        );
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use std::os::fd::AsRawFd;
            rename_at(
                self.dir.as_raw_fd(),
                Path::new(from.file_name().unwrap()),
                Path::new(to.file_name().unwrap()),
            )?;
        }
        #[cfg(windows)]
        rename_exclusive(from, to)?;
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        return Err(unsupported_move().into());
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        Ok(())
    }
}

#[cfg(windows)]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }
    // SAFETY: inspected paths have no embedded NUL; omit MOVEFILE_REPLACE_EXISTING.
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(test, not(any(windows, target_os = "linux", target_os = "macos"))))]
pub fn unsupported_move() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "Atomic no-replace state migration is unavailable on this platform.",
    )
}

pub fn move_state(from: &Path, to: &Path) -> Result<()> {
    inspect(from)?;
    inspect(to)?;
    #[cfg(test)]
    crate::tests::inject(crate::tests::Event::BeforeMove(to))?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    rename_exclusive(from, to).with_context(|| {
        format!(
            "Atomic no-replace state move failed: {} -> {}",
            from.display(),
            to.display()
        )
    })?;
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    return Err(unsupported_move().into());
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    Ok(())
}
