use super::*;
use crate::package::{END, OLD_END, OLD_OWNER, OLD_START, OWNER, START};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::LazyLock;

mod emitted;
mod portable;
mod python;
mod runtime;
mod state;
mod transaction;

const FUTURE: &str = "999.0.0";

// No test event, environment switch, or alternate move implementation is linked into the binary.
pub enum Event<'a> {
    Home,
    Inspect(&'a Path, &'a mut Option<u32>),
    Replace(&'a Path),
    Remove(&'a Path),
    Backup(&'a Path, &'a Path),
    BeforeMove(&'a Path),
    LockedPlan,
    AfterRetirement,
}

type Hook = Box<dyn Fn(Event<'_>) -> Result<()>>;
thread_local! { static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) }; }

pub fn inject(event: Event<'_>) -> Result<()> {
    HOOK.with_borrow(|hook| match hook {
        Some(callback) => callback(event),
        None => Ok(()),
    })
}

fn with_hook(hook: impl Fn(Event<'_>) -> Result<()> + 'static, action: impl FnOnce()) {
    HOOK.set(Some(Box::new(hook)));
    action();
    HOOK.set(None);
}

fn package() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_slice(&read(package().join("skills/catalog.json"))).unwrap());
static VERSION: LazyLock<String> =
    LazyLock::new(|| text(package().join("VERSION")).trim().to_owned());

fn names() -> impl Iterator<Item = &'static str> {
    CATALOG["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
}

fn legacy(name: &str, version: &str, owner: &str) -> Vec<u8> {
    format!("---\nname: {name}\ndescription: \"Previous managed skill\"\nmetadata: {{\"version\": \"{version}\"}}\n---\n{owner}\n\nprior bytes\n").into_bytes()
}

fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn read(path: impl AsRef<Path>) -> Vec<u8> {
    fs::read(path).unwrap()
}
fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}
fn mkdir(path: impl AsRef<Path>) {
    fs::create_dir_all(path).unwrap();
}
fn unlink(path: impl AsRef<Path>) {
    let path = path.as_ref();
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
        if path.symlink_metadata().unwrap().file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
            fs::remove_dir(path).unwrap();
            return;
        }
    }
    fs::remove_file(path).unwrap();
}
fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}
fn mtime(path: &Path) -> SystemTime {
    path.metadata().unwrap().modified().unwrap()
}
fn mode(path: &Path) -> Permissions {
    path.metadata().unwrap().permissions()
}

fn restrict(path: &Path) -> Permissions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, Permissions::from_mode(0o640)).unwrap();
    }
    mode(path)
}

fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

fn backups(path: &Path) -> Vec<Vec<u8>> {
    let prefix = format!("{}.bak-", path.file_name().unwrap().to_string_lossy());
    children(path.parent().unwrap())
        .into_iter()
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with(&prefix) && name != "SKILL.md.bak-existing"
        })
        .map(read)
        .collect()
}

#[cfg(windows)]
fn junction_to(target: &Path, link: &Path) {
    use std::os::windows::fs::MetadataExt;
    let result = std::process::Command::new("cmd")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(std::path::absolute(link).unwrap())
        .arg(std::path::absolute(target).unwrap())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let metadata = link.symlink_metadata().unwrap();
    assert_ne!(metadata.file_attributes() & 0x400, 0);
    assert_eq!(
        crate::fsops::reparse_tag(link, &metadata).unwrap(),
        Some(0xa0000003)
    );
}

fn symlink(target: &Path, link: &Path) {
    mkdir(link.parent().unwrap());
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let result = if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        };
        // Windows without SeCreateSymbolicLinkPrivilege: put a real name-surrogate at the same path.
        if let Err(e) = result {
            assert_eq!(e.raw_os_error(), Some(1314), "{e}");
            junction_to(
                if target.is_dir() {
                    target
                } else {
                    target.parent().unwrap()
                },
                link,
            );
        }
    }
    assert!(inspect(link)
        .unwrap_err()
        .to_string()
        .contains("redirecting reparse-point"));
}

fn remove_dir_link(link: &Path) {
    #[cfg(unix)]
    unlink(link);
    #[cfg(windows)]
    fs::remove_dir(link).unwrap();
}

type Files = BTreeMap<PathBuf, (Vec<u8>, SystemTime, Permissions)>;
fn snapshot(root: &Path) -> Files {
    let mut files = BTreeMap::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for path in children(&dir) {
            let info = path.symlink_metadata().unwrap();
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&info) & 0x400 != 0 {
                continue;
            }
            if info.is_dir() {
                dirs.push(path);
            } else if info.is_file() {
                files.insert(path.clone(), (read(&path), mtime(&path), mode(&path)));
            }
        }
    }
    files
}

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    project: PathBuf,
    skills: PathBuf,
    agents: PathBuf,
    skill: PathBuf,
    license: PathBuf,
}

struct Output {
    fail_after_move: bool,
    bytes: Vec<u8>,
}

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.fail_after_move && buf.starts_with(b"MIGRATED:") {
            return Err(io::Error::other(
                "injected state-only post-migration failure",
            ));
        }
        self.bytes.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let root = temp.path().canonicalize().unwrap();
        #[cfg(not(unix))]
        let root = temp.path().to_owned();
        let project = root.join("한글 project");
        mkdir(&project);
        let skills = root.join("agent skills");
        Self {
            agents: project.join("AGENTS.md"),
            skill: skills.join("chal-run/SKILL.md"),
            license: skills.join("chal-respond/LICENSE"),
            project,
            skills,
            root,
            _temp: temp,
        }
    }

    fn package_copy(&self, name: &str) -> PathBuf {
        let copy = self.root.join(name);
        for file in [
            "VERSION",
            "LICENSE",
            "templates/portable-block.md",
            "skills/catalog.json",
            "skills/respond/LICENSE",
        ] {
            write(copy.join(file), read(package().join(file)));
        }
        for name in names() {
            let file = format!("skills/{name}/SKILL.md");
            write(copy.join(&file), read(package().join(file)));
        }
        copy
    }

    fn invoke(
        &self,
        pkg: &Path,
        extra: &[&str],
        code: u8,
        fail_after_move: bool,
    ) -> (String, String) {
        let mut args = vec!["--project", s(&self.project)];
        if !extra.contains(&"--project-state-only") {
            args.extend(["--skills-dir", s(&self.skills)]);
        }
        args.extend(extra);
        let mut out = Output {
            bytes: Vec::new(),
            fail_after_move,
        };
        let mut err = Vec::new();
        let actual = match run(
            pkg,
            args.into_iter().map(OsString::from),
            &mut out,
            &mut err,
        ) {
            Ok(status) => status,
            Err(error) => {
                writeln!(err, "ERROR: {error:#}").unwrap();
                2
            }
        };
        let out = String::from_utf8(out.bytes).unwrap();
        let err = String::from_utf8(err).unwrap();
        assert_eq!(actual, code, "{extra:?}\n{out}\n{err}");
        (out, err)
    }

    fn run(&self, extra: &[&str], code: u8) -> (String, String) {
        self.invoke(package(), extra, code, false)
    }
    fn install(&self) {
        self.run(&[], 0);
    }
    fn check(&self, code: u8) {
        self.run(&["--check"], code);
    }
    fn snapshot(&self) -> Files {
        snapshot(&self.root)
    }

    fn refused(&self, pkg: &Path, extra: &[&str]) {
        let before = self.snapshot();
        for options in [extra.to_vec(), [extra, &["--check"]].concat()] {
            self.invoke(pkg, &options, 2, false);
            assert_eq!(before, self.snapshot());
        }
    }

    fn preflight_refused(&self) {
        self.refused(package(), &[]);
    }
    fn no_locks(&self) {
        for root in [&self.skills, &self.project] {
            for lock in LOCKS {
                assert!(!root.join(lock).exists());
            }
        }
    }

    fn seed_legacy(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut previous = BTreeMap::new();
        for name in CATALOG["legacy"].as_object().unwrap().keys() {
            let dir = self.skills.join(name);
            let path = dir.join("SKILL.md");
            let mut content = legacy(name, "0.4.0", OLD_OWNER);
            if name == "milestone-loop" {
                content = String::from_utf8(content)
                    .unwrap()
                    .replace('\n', "\r\n")
                    .into_bytes();
            }
            write(&path, &content);
            previous.insert(path, content);
            write(dir.join("user-notes.txt"), "keep sibling");
            write(dir.join("SKILL.md.bak-existing"), "keep old backup");
            if matches!(name.as_str(), "i-have-adhd" | "caldea-respond") {
                let license = dir.join("LICENSE");
                let bytes = b"previous license\r\nexact bytes\x00\n";
                write(&license, bytes);
                previous.insert(license, bytes.to_vec());
            }
        }
        previous
    }
}
