//! Interactive choices are made here, never by the transaction or an installer check.
mod project;

use crate::distribution::discovery;
use crate::fsops::{absolute, inspect, read_file, same_path};
use crate::{distribution, package, Change, Options, LOCKS};
use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::handoff;
use clap::{builder::OsStringValueParser, Arg, ArgAction, ArgMatches, Command};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

pub(super) use project::{annotate, Selection};

const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Global,
    Local,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    project: PathBuf,
    version: String,
    mode: Mode,
    root: PathBuf,
    pinned: bool,
    skip_version: Option<String>,
    until_init: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    chaldea_projects_v1: Vec<Record>,
}

impl Registry {
    fn read(root: &Path) -> Result<(Self, Option<Vec<u8>>)> {
        let path = root.join("projects.json");
        if let Some(info) = inspect(&path)? {
            ensure!(info.len() <= 1024 * 1024, "Oversized project registry");
        }
        let bytes = read_file(&path)?;
        let registry: Self = match bytes.as_deref() {
            Some(data) => {
                serde_json::from_slice(data).context("Invalid Chaldea project registry")?
            }
            None => Self::default(),
        };
        for (i, entry) in registry.chaldea_projects_v1.iter().enumerate() {
            ensure!(
                entry.project.is_absolute()
                    && entry.root.is_absolute()
                    && absolute(&entry.project)? == entry.project
                    && absolute(&entry.root)? == entry.root
                    && handoff::valid_version(&entry.version)
                    && entry
                        .skip_version
                        .as_deref()
                        .is_none_or(handoff::valid_version)
                    && !registry.chaldea_projects_v1[..i]
                        .iter()
                        .any(|p| same_path(&p.project, &entry.project)),
                "Invalid or duplicate project registration"
            );
        }
        Ok((registry, bytes))
    }

    fn find(&self, path: &Path) -> Option<&Record> {
        self.chaldea_projects_v1
            .iter()
            .find(|r| same_path(&r.project, path))
    }
}

fn path_arg(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_parser(OsStringValueParser::new())
        .value_name("PATH")
}

fn flag(name: &'static str) -> Arg {
    Arg::new(name).long(name).action(ArgAction::SetTrue)
}

fn cli(name: &str) -> Command {
    Command::new(format!("chaldea {name}"))
        .about(match name {
            "install" => "Publish a verified package to a private per-user installation",
            "update" => "Update one scope; a global update never changes a project",
            "doctor" => "Inspect local installation, selection and drift without any writes",
            _ => "Choose a local or shared installation for one project",
        })
        .no_binary_name(true)
        .arg(path_arg("home").help("Trusted private Chaldea root outside the checkout"))
         .arg(flag("no-register").requires_all(["global","home"]).help("Keep this explicit global installation isolated from user discovery"))
        .arg(path_arg("from").help("Approved extracted package or built source (no download)"))
        .arg(flag("global").conflicts_with_all(["project","projects","use","pin","to","skills-dir","target","harness","skip-version","until-init"]))
        .arg(path_arg("project").num_args(0..=1).default_missing_value(".").conflicts_with("projects"))
        .arg(flag("projects").conflicts_with_all(["skills-dir","use","target","harness","pin","skip-version","until-init"]))
        .arg(path_arg("select").requires("projects").action(ArgAction::Append).help("Registered project to update (repeat; no selection means preview only)"))
        .arg(path_arg("skills-dir").help("Existing custom portable root or explicitly selected local destination"))
        .arg(Arg::new("target").long("target").value_parser(["agents","claude"]))
        .arg(Arg::new("harness").long("harness").value_parser(["omp","portable","native"]).help("OMP supports explicit external skill loading; native installations stay separate"))
        .arg(Arg::new("use").long("use").value_parser(["local","global"]))
        .arg(Arg::new("to").long("to").value_name("VERSION").help("Explicitly select this installed or supplied release"))
        .arg(Arg::new("pin").long("pin").value_name("VERSION").conflicts_with("to").help("Keep the selected version across ordinary upgrades"))
        .arg(Arg::new("skip-version").long("skip-version").value_name("VERSION").conflicts_with_all(["until-init","pin","to","use"]))
        .arg(flag("until-init").conflicts_with_all(["pin","to","use"]).help("Defer upgrade suggestions until next init"))
        .arg(flag("yes").conflicts_with_all(["check","json"]).help("Approve the named scope noninteractively"))
        .arg(flag("check").help("Preview only; 0 matches, 1 pending, 2 conflict"))
        .arg(flag("json").help("Read-only structured preview"))
}

fn argument_path(p: &OsString, name: &str) -> Result<PathBuf> {
    ensure!(!p.is_empty(), "Empty --{name}");
    let raw = Path::new(p);
    ensure!(
        !matches!(name, "home" | "from") || raw.is_absolute(),
        "Expected absolute --{name}"
    );
    ensure!(
        !raw.components()
            .any(|c| c == std::path::Component::ParentDir),
        "Use --{name} without '..'"
    );
    absolute(raw)
}

fn path(args: &ArgMatches, name: &str) -> Result<Option<PathBuf>> {
    args.get_one::<OsString>(name)
        .map(|p| argument_path(p, name))
        .transpose()
}

fn selected_home(args: &ArgMatches) -> Result<Option<PathBuf>> {
    if let Some(dir) = path(args, "home")? {
        return Ok(Some(dir));
    }
    let exe = std::env::current_exe()?;
    if exe.file_stem().is_some_and(|n| n == "chaldea") {
        if let Some(bin) = exe.parent().filter(|p| p.ends_with("bin")) {
            let home = bin.parent().context("Invalid Chaldea bin directory")?;
            #[cfg(windows)]
            if let Some(drive) = home
                .to_str()
                .and_then(|s| s.strip_prefix(r"\\?\"))
                .filter(|s| Path::new(s).is_absolute())
            {
                return absolute(Path::new(drive)).map(Some);
            }
            return absolute(home).map(Some);
        }
    }
    Ok(None)
}

fn source_root(args: &ArgMatches, packaged: Option<OsString>) -> Result<Option<PathBuf>> {
    if let Some(root) = path(args, "from")? {
        return Ok(Some(root));
    }
    let Some(root) = packaged else {
        return Ok(None);
    };
    ensure!(
        Path::new(&root).is_absolute(),
        "Expected an absolute package root"
    );
    Ok(Some(absolute(Path::new(&root))?))
}

fn ask(out: &mut dyn Write, message: &str) -> Result<String> {
    write!(out, "{message} ")?;
    out.flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(answer.trim().to_ascii_lowercase())
}

struct Request<'a> {
    command: &'a str,
    args: ArgMatches,
    root: PathBuf,
    discovered: bool,
    source: Option<PathBuf>,
    versions: Vec<String>,
    interactive: bool,
}

impl Request<'_> {
    fn value(&self, key: &str) -> Option<&str> {
        self.args.get_one::<String>(key).map(String::as_str)
    }

    fn confirm(&self, out: &mut dyn Write) -> Result<bool> {
        Ok(self.args.get_flag("yes")
            || (self.interactive
                && matches!(
                    ask(out, "Apply exactly this change? [y/N]")?.as_str(),
                    "y" | "yes"
                )))
    }

    fn global(&self, out: &mut dyn Write) -> Result<u8> {
        let source = self.source.as_deref().context(
            "Supply --from with the verified package or use its install.sh; no automatic downloads",
        )?;
        let registration =
            discovery::Registration::plan(&self.root, source, self.args.get_flag("no-register"))?;
        if self.args.get_flag("json") {
            let mut preview = Vec::new();
            let status = distribution::publish(&self.root, source, true, &mut preview)?
                .max(u8::from(registration.is_some()));
            writeln!(
                out,
                "{}",
                json!({"home":self.root,"package":source,"version":CLI_VERSION,
                     "register_home":registration.as_ref().map(|r| &r.path),
                     "changes":String::from_utf8(preview)?,"exit":status})
            )?;
            return Ok(status);
        }
        writeln!(
            out,
            "Global package {} from {:?} → {:?}. No project will be changed.",
            env!("CARGO_PKG_VERSION"),
            source,
            self.root
        )?;
        if let Some(plan) = &registration {
            writeln!(
                out,
                "MISSING: register this home for discovery at {:?}.",
                plan.path
            )?;
        }
        let mut approved = false;
        let status = distribution::publish_approved(&self.root, source, out, |out, contents| {
            writeln!(
                out,
                "MISSING: {contents}; publish this release and its management CLI."
            )?;
            approved = self.confirm(out)?;
            Ok(approved)
        })?;
        if status == 0 {
            if let Some(plan) = registration {
                // An unchanged release does not invoke the publication prompt.
                if !approved && !self.confirm(out)? {
                    return Ok(1);
                }
                plan.publish(&self.root).context(
                    "Package installed but home registration failed; review and retry with --home",
                )?;
            }
            writeln!(
                out,
                "Review registered projects with update --projects --check. None selected."
            )?;
        }
        Ok(status)
    }

    fn batch(&self, out: &mut dyn Write, err: &mut dyn Write) -> Result<u8> {
        let (registry, _) = Registry::read(&self.root)?;
        let mut projects = Vec::new();
        if let Some(selected) = self.args.get_many::<OsString>("select") {
            for item in selected {
                let project = argument_path(item, "select")?;
                ensure!(
                    registry.find(&project).is_some(),
                    "Unregistered selection: {project:?}"
                );
                ensure!(
                    !projects.iter().any(|p: &PathBuf| same_path(p, &project)),
                    "Duplicate project selection"
                );
                projects.push(project);
            }
        }
        if projects.is_empty() {
            // Registration is not authority to open a worktree, even for a preview.
            if self.args.get_flag("json") {
                writeln!(
                    out,
                    "{}",
                    json!({"inventory_only":true,"projects":registry.chaldea_projects_v1,
                    "global_versions":self.versions,"cli_version":CLI_VERSION,
                    "root_version":self.versions.last(),"exit":0})
                )?;
            } else {
                writeln!(
                    out,
                    "Inventory only; files not checked. CLI {CLI_VERSION}, shared releases: {:?}",
                    self.versions
                )?;
                for item in registry.chaldea_projects_v1 {
                    writeln!(
                        out,
                        "{:?}: {:?} {} (pin={}, skip={:?}, defer={})",
                        item.project,
                        item.mode,
                        item.version,
                        item.pinned,
                        item.skip_version,
                        item.until_init
                    )?;
                }
                writeln!(
                    out,
                    "Repeat --select PATH for each approved project to check or update."
                )?;
            }
            return Ok(0);
        }
        let mut status = 0;
        let mut results = Vec::new();
        for project in projects {
            let mut log = Vec::new();
            let sink: &mut dyn Write = if self.args.get_flag("json") {
                &mut log
            } else {
                &mut *out
            };
            let code = match self.project(&project, sink, err) {
                Ok(code) => {
                    if self.args.get_flag("json") {
                        results.push(serde_json::from_slice::<Value>(&log)?);
                    }
                    code
                }
                Err(e) => {
                    if self.args.get_flag("json") {
                        results.push(json!({"project":project,"recommendation":"hold","error":format!("{e:#}"),"exit":2}));
                    } else {
                        writeln!(err, "BLOCKED {project:?}: {e:#}")?;
                    }
                    2
                }
            };
            status = status.max(code);
        }
        if self.args.get_flag("json") {
            writeln!(out, "{}", json!({"projects":results,"exit":status}))?;
        }
        Ok(status)
    }
}

pub(super) fn run(
    command: &str,
    args: impl Iterator<Item = OsString>,
    packaged: Option<OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<u8> {
    let args = cli(command).try_get_matches_from(args)?;
    let structured = args.get_flag("json");
    let result = (|| {
        let global = args.get_flag("global");
        let batch = args.get_flag("projects");
        ensure!(
            !global || matches!(command, "install" | "update"),
            "Use install or update for --global"
        );
        ensure!(
            command != "install" || global,
            "Use install --global or init --project PATH"
        );
        ensure!(
            !batch || matches!(command, "update" | "doctor"),
            "Use update or doctor for --projects"
        );
        ensure!(
            command != "doctor" || !args.get_flag("yes"),
            "doctor is read-only"
        );
        ensure!(
            command != "doctor"
                || (!args.get_flag("until-init")
                    && !["use", "pin", "to", "skip-version"]
                        .iter()
                        .any(|key| args.contains_id(key))),
            "doctor checks the active selection; preview changes with init or update --check"
        );
        for key in ["to", "pin", "skip-version"] {
            if let Some(v) = args.get_one::<String>(key) {
                ensure!(handoff::valid_version(v), "Invalid --{key}; expected X.Y.Z");
            }
        }
        let (root, discovered) = if let Some(root) = selected_home(&args)? {
            (root, false)
        } else if let Some(root) = discovery::lookup()? {
            (root, true)
        } else {
            (discovery::default_home()?, false)
        };
        let source = source_root(&args, packaged)?;
        let interactive = !structured
            && !args.get_flag("check")
            && !args.get_flag("yes")
            && command != "doctor"
            && io::stdin().is_terminal();
        let mut req = Request {
            command,
            args,
            root,
            discovered,
            source,
            versions: Vec::new(),
            interactive,
        };
        if discovered || !global {
            req.versions = distribution::versions(&req.root)?;
        }
        if discovered {
            let latest = req.versions.last().with_context(|| {
                format!(
                    "Registered home {:?} is missing its packages; verify --home",
                    req.root
                )
            })?;
            distribution::verify(&req.root, latest)?;
        }
        if global {
            return req.global(out);
        }
        for lock in LOCKS {
            ensure!(
                inspect(&req.root.join(lock))?.is_none(),
                "Global installation is locked"
            );
        }
        if batch {
            return req.batch(out, err);
        }
        let project = path(&req.args, "project")?.unwrap_or(std::env::current_dir()?);
        req.project(&project, out, err)
    })();
    match result {
        Err(e) if structured => {
            writeln!(
                out,
                "{}",
                json!({"mode":null,"installed_version":null,"global_versions":[],
                "cli_version":CLI_VERSION,"root_version":null,"compatibility":"hold",
                "recommendation":"hold","error":format!("{e:#}"),"exit":2})
            )?;
            Ok(2)
        }
        other => other,
    }
}
