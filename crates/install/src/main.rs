mod distribution;
mod fsops;
mod management;
mod package;
mod state;
#[cfg(test)]
mod tests;

use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::handoff;
use chrono::{DateTime, Utc};
use clap::{builder::OsStringValueParser, Arg, ArgAction, Command};
use fsops::{absolute, backup_file, home, inspect, read_file, same_path, update_if_unchanged};
use package::COUNT;
use state::Migration;
use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

const LOCKS: [&str; 2] = [".caldea-install.lock", ".chaldea-install.lock"];

struct Options {
    package: PathBuf,
    version: String,
    project: PathBuf,
    skills: Option<PathBuf>,
    legacy_python: Option<fsops::PinnedDir>,
    runtime: Option<fsops::PinnedDir>,
    workflow_host: Option<fsops::PinnedDir>,
    selection: Option<management::Selection>,
    check: bool,
}

impl Options {
    fn parse(package: &Path, args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let package = absolute(package)?;
        let version =
            read_file(&package.join("VERSION"))?.context("Cannot read package VERSION")?;
        let version = std::str::from_utf8(&version)?.trim().to_owned();
        ensure!(
            handoff::valid_version(&version),
            "VERSION must use major.minor.patch format."
        );
        let args = Command::new("Chaldea")
            .about("Install Chaldea skills and merge its managed AGENTS block")
            .after_help("State migration requires atomic no-replace moves: native Windows, Linux renameat2, or macOS renamex_np. Unsupported systems/filesystems fail closed; there is no overwriting fallback. Symlinks and redirecting Windows reparse points are refused.")
            .version(version.clone()).no_binary_name(true).infer_long_args(true).args_override_self(true)
            .disable_version_flag(true)
            .arg(Arg::new("version").long("version").action(ArgAction::Version).help("Print version"))
            .arg(Arg::new("project").long("project").value_parser(OsStringValueParser::new()).default_value(".").help("Existing target project directory"))
            .arg(Arg::new("target").long("target").value_parser(["agents", "claude"]).default_value("agents"))
            .arg(Arg::new("skills-dir").long("skills-dir").value_parser(OsStringValueParser::new()).help("Override the target skill root"))
            .arg(Arg::new("runtime-dir").long("runtime-dir").value_name("ABS").value_parser(OsStringValueParser::new())
                .conflicts_with("project-state-only").help("Install the packaged runtime in a separate, existing trusted absolute directory"))
            .arg(Arg::new("workflow-host").long("workflow-host").value_name("ABS").value_parser(OsStringValueParser::new())
                .requires("runtime-dir").conflicts_with("project-state-only").help("Bind the runtime to an existing private workflow host for this worktree"))
            .arg(Arg::new("legacy-python-root").long("legacy-python-root").value_parser(OsStringValueParser::new())
                .conflicts_with("project-state-only").help("Back up and retire verified scripts in this separate, stopped Chaldea v0.12.0 Python package"))
            .arg(Arg::new("check").long("check").action(ArgAction::SetTrue).help("Read-only installation comparison"))
            .arg(Arg::new("project-state-only").long("project-state-only").action(ArgAction::SetTrue).help("Migrate project state only; preserve AGENTS and ignore skill-target options"))
            .try_get_matches_from(args)?;
        let project = absolute(Path::new(args.get_one::<OsString>("project").unwrap()))?;
        ensure!(
            inspect(&project)?.is_some_and(|metadata| metadata.is_dir()),
            "Target project does not exist: {}",
            project.display()
        );
        let skills = if args.get_flag("project-state-only") {
            None
        } else {
            let root = match args
                .get_one::<OsString>("skills-dir")
                .filter(|s| !s.is_empty())
            {
                Some(path) => absolute(Path::new(path))?,
                None => absolute(
                    &home()?
                        .join(format!(".{}", args.get_one::<String>("target").unwrap()))
                        .join("skills"),
                )?,
            };
            inspect(&root)?;
            ensure!(
                !package::MARKERS
                    .iter()
                    .any(|marker| root.to_string_lossy().contains(marker)),
                "The skill root cannot contain managed AGENTS markers."
            );
            Some(root)
        };
        let legacy_python = args
            .get_one::<OsString>("legacy-python-root")
            .map(|value| {
                ensure!(
                    !value.is_empty(),
                    "Specify the retired Python package directory"
                );
                ensure!(
                    !Path::new(value)
                        .components()
                        .any(|c| c == std::path::Component::ParentDir),
                    "Use a retired package path without '..' components"
                );
                fsops::PinnedDir::pin(&absolute(Path::new(value))?)
            })
            .transpose()?;
        let trusted_dir = |name: &str| {
            args.get_one::<OsString>(name)
                .map(|value| {
                    let path = Path::new(value);
                    ensure!(
                        path.is_absolute()
                            && !path
                                .components()
                                .any(|c| c == std::path::Component::ParentDir),
                        "--{name} requires an absolute path without '..' components"
                    );
                    fsops::PinnedDir::pin(&absolute(path)?)
                        .with_context(|| format!("Invalid --{name} directory: {}", path.display()))
                })
                .transpose()
        };
        Ok(Self {
            package,
            version,
            project,
            skills,
            legacy_python,
            runtime: trusted_dir("runtime-dir")?,
            workflow_host: trusted_dir("workflow-host")?,
            selection: None,
            check: args.get_flag("check"),
        })
    }

    fn pinned_dirs(&self) -> impl Iterator<Item = &fsops::PinnedDir> {
        self.legacy_python.iter().chain(&self.runtime)
    }

    fn check_pins(&self) -> Result<()> {
        // The host is read-only: pin its identity, but never create installer locks there.
        self.pinned_dirs()
            .chain(&self.workflow_host)
            .try_for_each(fsops::PinnedDir::check)
    }

    fn plan(&self) -> Result<Plan> {
        inspect(&self.package.join("VERSION"))?;
        if let Some(selection) = self.selection.as_ref().filter(|s| s.preference_only()) {
            let mut files = Vec::new();
            selection.prepare(self, &mut files)?;
            return Ok(Plan {
                files,
                migration: None,
                binding: None,
            });
        }
        let mut files = package::plan_files(self)?;
        if let Some(selection) = &self.selection {
            selection.prepare(self, &mut files)?;
        }
        let migration = Migration::plan(&self.project, self.skills.as_deref())?;
        let separate = |root: &Path, other: &Path| -> Result<()> {
            ensure!(
                !fsops::contains_directory(root, other)?
                    && !fsops::contains_directory(other, root)?,
                "Installation directories must be separate: {} and {}",
                root.display(),
                other.display()
            );
            Ok(())
        };
        for pinned in self.pinned_dirs() {
            pinned.check()?;
            for other in [&self.package, &self.project, self.skills.as_ref().unwrap()] {
                separate(&pinned.path, other)?;
            }
        }
        let mut binding = None;
        if let Some(runtime) = &self.runtime {
            if let Some(legacy) = &self.legacy_python {
                separate(&runtime.path, &legacy.path)?;
            }
            binding = package::plan_runtime(self, &runtime.path, &mut files)?;
            if let Some(approved) = &binding {
                let config = &approved.config;
                handoff::disjoint(&runtime.path, &config.worktree)?;
                for private in std::iter::once(&approved.host)
                    .chain(&config.settings_global)
                    .chain(&config.settings_host)
                {
                    for other in [&self.package, self.skills.as_ref().unwrap()]
                        .into_iter()
                        .chain(self.pinned_dirs().map(|d| &d.path))
                    {
                        separate(private, other)?;
                    }
                }
            }
        }
        if let Some(pinned) = &self.legacy_python {
            package::plan_python_cleanup(pinned, &self.version, &mut files)?;
        }
        self.check_pins()?;
        Ok(Plan {
            files,
            migration,
            binding,
        })
    }

    fn execute(&self, preview: Plan, out: &mut dyn Write, err: &mut dyn Write) -> Result<u8> {
        let mut locks = Vec::new();
        let mut shared = self.selection.as_ref().and_then(|s| s.home.as_deref());
        if self.workflow_host.is_some() {
            if let Some(root) = handoff::versioned_home(&self.runtime.as_ref().unwrap().path)? {
                distribution::check_home(root)?;
                shared = Some(root);
            }
        }
        let read_only_skills = self
            .selection
            .as_ref()
            .is_some_and(|s| s.read_only_skills());
        for root in std::iter::once(self.project.as_path())
            .chain(self.skills.as_deref().filter(|_| !read_only_skills))
            .chain(self.pinned_dirs().map(|d| d.path.as_path()))
            .chain(shared)
        {
            for name in LOCKS {
                let lock = root.join(name);
                ensure!(
                    inspect(&lock)?.is_none(),
                    "Concurrent installation or stale lock requires inspection: {}",
                    lock.display()
                );
                if !locks.iter().any(|p: &PathBuf| same_path(p, &lock)) {
                    locks.push(lock);
                }
            }
        }
        if self.check {
            return preview.check(out, self.skills.is_none());
        }
        let preflight = preview.binding;
        let approved = self
            .selection
            .as_ref()
            .map(|_| (preview.files, preview.migration));
        locks.sort();
        let mut created = Vec::new();
        let mut held = Vec::new();
        let result = (|| -> Result<bool> {
            if let Some(home) = shared {
                distribution::create_home(home, &mut created)?;
            }
            if let Some(root) = self.skills.as_ref().filter(|_| !read_only_skills) {
                let missing: Vec<_> = root.ancestors().take_while(|p| !p.exists()).collect();
                for dir in missing.into_iter().rev() {
                    inspect(dir)?;
                    match fs::create_dir(dir) {
                        Ok(()) => created.push(dir.to_owned()),
                        Err(e)
                            if e.kind() == io::ErrorKind::AlreadyExists
                                && inspect(dir)?.is_some_and(|m| m.is_dir()) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            for lock in &locks {
                inspect(lock)?;
                let pinned = self
                    .pinned_dirs()
                    .find(|root| lock.parent() == Some(root.path.as_path()));
                let acquired = match pinned {
                    Some(root) => root.lock(lock, true),
                    None => fs::create_dir(lock),
                };
                if let Err(e) = acquired {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        bail!(
                            "Concurrent installation or stale lock requires inspection: {}",
                            lock.display()
                        );
                    }
                    return Err(e.into());
                }
                held.push((lock, pinned));
            }
            // All plans used for writes are rebuilt with the project and shared-root locks held.
            let plan = self.plan()?;
            #[cfg(test)]
            tests::inject(tests::Event::LockedPlan)?;
            ensure!(
                plan.binding == preflight,
                "Workflow binding changed after preflight"
            );
            if let Some((files, migration)) = approved {
                ensure!(
                    plan.files.len() == files.len()
                        && plan.files.iter().zip(files).all(|(new, old)| {
                            new.path == old.path && new.old == old.old && new.new == old.new
                        })
                        && plan.migration == migration,
                    "Installation changed since preview; review the new plan"
                );
            }
            self.check_pins()?;
            if plan.is_empty() {
                plan.check_binding(self)?;
                return Ok(false);
            }
            if let Some(binding) = &plan.binding {
                ensure!(
                    handoff::prepare(&binding.host, &binding.runtime_sha256)? == *binding,
                    "Workflow host changed after locked planning"
                );
            }
            plan.apply(out, err, self)?;
            Ok(true)
        })();
        let mut failures = Vec::new();
        for (lock, pinned) in held.into_iter().rev() {
            let release = match pinned {
                Some(root) => root.lock(lock, false).map_err(anyhow::Error::from),
                None => inspect(lock).and_then(|_| Ok(fs::remove_dir(lock)?)),
            };
            if let Err(e) = release {
                failures.push(e.to_string());
                let _ = writeln!(err, "LOCK_RELEASE_FAILED: {}: {e:#}", lock.display());
            }
        }
        for dir in created.into_iter().rev() {
            // Installed content or a concurrent writer may now own the directory.
            if inspect(&dir).is_ok() {
                let _ = fs::remove_dir(dir);
            }
        }
        let changed = result?;
        ensure!(
            failures.is_empty(),
            "Cannot release installation locks: {}",
            failures.join("; ")
        );
        if !changed {
            writeln!(out, "UNCHANGED: installation already matches.")?;
        } else if let Some(selection) = &self.selection {
            if selection.preference_only() {
                writeln!(out, "PASS: preference saved; project files unchanged.")?;
            } else {
                writeln!(
                    out,
                    "PASS: selection saved. Reload the harness and verify loaded versions."
                )?;
            }
        } else if self.skills.is_none() {
            writeln!(
                out,
                "PASS: project state migration complete; AGENTS and skill roots unchanged."
            )?;
        } else {
            writeln!(out, "PASS: installed {COUNT} skills. External services/MCP/hooks remain unchanged; see docs/install.md.")?;
        }
        Ok(0)
    }
}

struct Change {
    path: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    install_mode: Option<Permissions>,
    retired_parent: Option<fsops::PinnedDir>,
}

impl Change {
    fn apply(
        &self,
        stamp: &str,
        out: &mut dyn Write,
        pinned: Option<&fsops::PinnedDir>,
    ) -> Result<Option<Permissions>> {
        if let Some(root) = pinned {
            root.check()?;
        }
        let path = &self.path;
        let local;
        let retirement = if let Some(parent) = self.retired_parent.as_ref() {
            parent.check()?;
            Some(parent)
        } else if self.new.is_none() {
            local = fsops::PinnedDir::pin(path.parent().unwrap())?;
            Some(&local)
        } else {
            None
        };
        ensure!(
            read_file(path)? == self.old,
            "File changed after preflight: {}",
            path.display()
        );
        if self.old.is_none() && pinned.is_none() {
            fs::create_dir_all(path.parent().unwrap())?;
        }
        let mode = if let Some(bytes) = &self.old {
            let metadata = inspect(path)?.context("File disappeared after preflight")?;
            let suffix = getrandom::u32()?;
            let backup = path.with_file_name(format!(
                "{}.bak-{stamp}-{suffix:08x}",
                path.file_name().unwrap().to_string_lossy()
            ));
            if let Some(parent) = retirement {
                // Capture the actual directory entry, not a copy followed by a
                // racy unlink. Never replace a concurrent edit on restoration.
                #[cfg(test)]
                tests::inject(tests::Event::Remove(path))?;
                parent.capture(path, &backup)?;
                let result = (|| -> Result<()> {
                    ensure!(
                        parent.read(&backup)? == *bytes,
                        "File changed after preflight: {}",
                        path.display()
                    );
                    writeln!(out, "BACKUP: {}", backup.display())?;
                    Ok(())
                })();
                if let Err(error) = result {
                    parent.rename(&backup, path).with_context(|| {
                        format!(
                            "{error:#}; cannot restore {}, preserved at {}",
                            path.display(),
                            backup.display()
                        )
                    })?;
                    // Preserve the approved snapshot as well as the restored concurrent edit.
                    parent.restore(
                        &backup,
                        bytes,
                        &metadata.permissions(),
                        metadata.modified()?,
                    )?;
                    return Err(error);
                }
                return Ok(Some(metadata.permissions()));
            }
            backup_file(
                &backup,
                bytes,
                &metadata.permissions(),
                metadata.modified()?,
            )?;
            writeln!(out, "BACKUP: {}", backup.display())?;
            Some(metadata.permissions())
        } else {
            None
        };
        ensure!(
            update_if_unchanged(
                path,
                self.old.as_deref(),
                self.new.as_deref(),
                self.install_mode.as_ref().or(mode.as_ref()),
                pinned
            )?,
            "File changed after preflight: {}",
            path.display()
        );
        Ok(mode)
    }

    fn rollback(
        &self,
        mode: Option<&Permissions>,
        err: &mut dyn Write,
        pinned: Option<&fsops::PinnedDir>,
    ) -> Result<()> {
        if let Some(parent) = &self.retired_parent {
            return parent.restore(
                &self.path,
                self.old.as_deref().unwrap(),
                mode.unwrap(),
                SystemTime::now(),
            );
        }
        if !update_if_unchanged(
            &self.path,
            self.new.as_deref(),
            self.old.as_deref(),
            mode,
            pinned,
        )? {
            writeln!(
                err,
                "ROLLBACK_SKIPPED: concurrent change: {}",
                self.path.display()
            )?;
        }
        Ok(())
    }
}

struct Plan {
    files: Vec<Change>,
    migration: Option<Migration>,
    binding: Option<handoff::Binding>,
}

impl Plan {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.migration.is_none()
    }

    fn check_binding(&self, options: &Options) -> Result<()> {
        if let Some(binding) = &self.binding {
            let bin = &options.runtime.as_ref().unwrap().path;
            ensure!(
                handoff::load(bin, &binding.config.worktree)? == *binding,
                "Workflow binding changed during installation"
            );
        }
        Ok(())
    }

    fn check(&self, out: &mut dyn Write, state_only: bool) -> Result<u8> {
        for change in &self.files {
            let status = if change.new.is_some() {
                "MISSING_OR_DRIFT"
            } else {
                "LEGACY_MANAGED"
            };
            writeln!(out, "{status}: {}", change.path.display())?;
        }
        if let Some(m) = &self.migration {
            writeln!(
                out,
                "STATE_MIGRATION: {} -> {}",
                m.source.display(),
                m.destination.display()
            )?;
        }
        if !self.is_empty() {
            return Ok(1);
        }
        if state_only {
            writeln!(out, "PASS: project state matches (read-only check).")?;
        } else {
            writeln!(
                out,
                "PASS: {COUNT} skills, license notices, and AGENTS match (read-only check)."
            )?;
        }
        Ok(0)
    }

    fn apply(&self, out: &mut dyn Write, err: &mut dyn Write, options: &Options) -> Result<()> {
        if let Some(migration) = &self.migration {
            migration.apply()?;
        }
        let mut written = Vec::with_capacity(self.files.len());
        let result = (|| -> Result<()> {
            if let Some(m) = &self.migration {
                writeln!(out, "BACKUP: {}", m.backup.display())?;
                writeln!(
                    out,
                    "MIGRATED: {} -> {}",
                    m.source.display(),
                    m.destination.display()
                )?;
            }
            let now = DateTime::<Utc>::from(SystemTime::now());
            let stamp = now.format("%Y%m%dT%H%M%S.%6fZ").to_string();
            for change in &self.files {
                if let (Some(root), Some(_)) = (&options.legacy_python, &change.retired_parent) {
                    root.check()?;
                }
                let runtime = options
                    .runtime
                    .as_ref()
                    .filter(|dir| change.path.parent() == Some(dir.path.as_path()));
                let mode = change
                    .apply(&stamp, out, runtime)
                    .with_context(|| change.path.display().to_string())?;
                written.push((change, mode, runtime));
                #[cfg(test)]
                if change.retired_parent.is_some() {
                    tests::inject(tests::Event::AfterRetirement)?;
                }
                let status = if change.new.is_some() {
                    "INSTALLED"
                } else {
                    "REMOVED_LEGACY"
                };
                writeln!(out, "{status}: {}", change.path.display())?;
            }
            self.check_binding(options)?;
            options.check_pins()
        })();
        if result.is_err() {
            for (change, mode, runtime) in written.into_iter().rev() {
                if let Err(e) = change.rollback(mode.as_ref(), err, runtime) {
                    let _ = writeln!(err, "ROLLBACK_FAILED: {}: {e:#}", change.path.display());
                }
            }
            if let Some(m) = &self.migration {
                if let Err(e) = m.rollback() {
                    let _ = writeln!(
                        err,
                        "ROLLBACK_FAILED: {}: {e:#}; backup: {}",
                        m.destination.display(),
                        m.backup.display()
                    );
                }
            }
        }
        result
    }
}

fn run(
    package: &Path,
    args: impl IntoIterator<Item = OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<u8> {
    let mut args = args.into_iter().peekable();
    if let Some(command @ ("install" | "init" | "update" | "doctor")) =
        args.peek().and_then(|arg| arg.to_str())
    {
        let command = command.to_owned();
        args.next();
        // The installed launcher must not adopt a caller's checkout or package environment.
        let packaged = if std::env::current_exe()?
            .file_stem()
            .is_some_and(|s| s == "chaldea-install")
        {
            std::env::var_os("CHALDEA_PACKAGE_ROOT")
        } else {
            None
        };
        return management::run(&command, args, packaged, out, err);
    }
    if std::env::current_exe()?
        .file_stem()
        .is_some_and(|n| n == "chaldea")
    {
        match args.next().as_deref().and_then(|s|s.to_str()) {
            None | Some("-h" | "--help") => writeln!(out,"chaldea install --global | init | update | doctor\nUse COMMAND --help for scope and approval options.")?,
            Some("--version" | "-V") => writeln!(out,"Chaldea {}",env!("CARGO_PKG_VERSION"))?,
            _ => bail!("Expected install, init, update or doctor"),
        }
        return Ok(0);
    }
    let options = Options::parse(package, args)?;
    let code = options.execute(options.plan()?, out, err)?;
    if options.skills.is_some() && which::which("elan").is_err() {
        writeln!(out, "NOTICE: Lean toolchain manager elan not found on PATH; agents install it per https://github.com/tipsy-kereru/chaldea/blob/v{}/docs/install.md#6-lean-toolchain", options.version)?;
    }
    Ok(code)
}

fn main() -> ExitCode {
    let package = std::env::var_os("CHALDEA_PACKAGE_ROOT").unwrap_or_else(|| OsString::from("."));
    match run(
        Path::new(&package),
        std::env::args_os().skip(1),
        &mut io::stdout(),
        &mut io::stderr(),
    ) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            if let Some(cli) = error.downcast_ref::<clap::Error>() {
                cli.exit();
            }
            eprintln!("ERROR: {error:#}");
            ExitCode::from(2)
        }
    }
}
