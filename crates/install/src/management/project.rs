use super::*;
use crate::fsops::{contains_directory, same_directory};
use crate::package::{compare_versions, refuse_downgrade};

const MODE: &str = "Chaldea installation: ";
const PIN: &str = "Chaldea pin: ";
const ROOT: &str = "Actual portable skill root (JSON path): ";

#[derive(Default)]
struct Declaration {
    version: Option<String>,
    root: Option<PathBuf>,
    mode: Option<Mode>,
    pinned: bool,
    registered: bool,
}

impl Declaration {
    fn read(project: &Path) -> Result<Self> {
        let bytes = read_file(&project.join("AGENTS.md"))?.unwrap_or_default();
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes)?;
        let Some((range, version)) = package::declaration(text)? else {
            return Ok(Self::default());
        };
        let block = &text[range];
        let field = |key: &str| -> Result<Option<&str>> {
            let mut values = block.lines().filter_map(|line| line.strip_prefix(key));
            let first = values.next();
            ensure!(
                values.next().is_none(),
                "Ambiguous Chaldea installation metadata"
            );
            Ok(first)
        };
        let root = field(ROOT)?
            .map(|value| -> Result<PathBuf> {
                let path: PathBuf =
                    serde_json::from_str(value.strip_suffix('.').context("Malformed skill root")?)?;
                ensure!(
                    path.is_absolute() && absolute(&path)? == path,
                    "Invalid project skill root"
                );
                absolute(&path)
            })
            .transpose()?;
        let mode = match field(MODE)? {
            Some("global") => Some(Mode::Global),
            Some("local") => Some(Mode::Local),
            None => None,
            _ => bail!("Unknown installation mode"),
        };
        let pin = field(PIN)?;
        ensure!(
            pin.is_none() || pin == version,
            "Pin differs from project version"
        );
        ensure!(
            mode.is_none() || (root.is_some() && version.is_some()),
            "Incomplete project selection"
        );
        Ok(Self {
            version: version.map(str::to_owned),
            root,
            mode,
            pinned: pin.is_some(),
            registered: field("Workflow engine hint (JSON path): ")?.is_some(),
        })
    }
}

// Inspect only known names. Checkout text must not supply a location to read or write.
fn installed(root: &Path) -> Result<(Option<String>, usize)> {
    if inspect(root)?.is_none() {
        return Ok((None, 0));
    }
    let catalog = &package::CATALOG;
    let names = catalog["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| format!("chal-{}", n.as_str().unwrap()));
    let mut version = None;
    let mut count = 0;
    for name in names.chain(catalog["legacy"].as_object().unwrap().keys().cloned()) {
        let path = root.join(&name).join("SKILL.md");
        if let Some(bytes) = read_file(&path)? {
            let Some(v) = package::skill_header(&bytes, &name, None) else {
                if name.starts_with("chal-") {
                    bail!("Unowned skill: {path:?}");
                }
                continue;
            };
            if let Some(current) = &version {
                ensure!(
                    current == &v,
                    "Mixed skill versions at {root:?}: found {v} in {name} alongside {current}; reconcile this root"
                );
            }
            if name.starts_with("chal-") {
                count += 1;
            }
            version = Some(v);
        }
    }
    Ok((version, count))
}

// Resolve only the approved destination, never the paths of other registrants.
// Canonicalizing its existing prefix also expands short and case aliases.
fn local_key(root: &Path) -> Result<PathBuf> {
    for parent in root.ancestors() {
        if inspect(parent)?.is_some() {
            let mut prefix = parent.canonicalize()?;
            if parent != root {
                prefix.push(root.strip_prefix(parent)?);
            }
            return Ok(prefix);
        }
    }
    bail!("Local skill root has no existing parent")
}

// Keep the exact spelling already rendered for this project. Only the private
// registry can supply an alias; never open a path from a checkout to compare it.
fn selection_home<'a>(home: &'a Path, previous: Option<&'a Record>) -> Result<&'a Path> {
    let Some(old) = previous.filter(|old| old.mode == Mode::Global) else {
        return Ok(home);
    };
    let prior = old
        .root
        .ancestors()
        .nth(3)
        .context("Invalid registered global root")?;
    if prior == home {
        return Ok(home);
    }
    ensure!(
        old.root == prior.join("packages").join(&old.version).join("portable")
            && same_home_alias(home, prior)?,
        "Registered global root differs from the selected home"
    );
    Ok(prior)
}

// Let the volume decide case and normalization. Check one name at a time
// under an already matched parent, not an arbitrary path from the registry.
fn same_home_alias(home: &Path, prior: &Path) -> Result<bool> {
    handoff::validate_local_path(prior)?;
    #[cfg(windows)]
    {
        fn drive(path: &Path) -> Option<u8> {
            use std::path::{Component, Prefix};
            let Component::Prefix(prefix) = path.components().next()? else {
                return None;
            };
            match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(d.to_ascii_uppercase()),
                _ => None,
            }
        }
        if drive(home) != drive(prior) {
            return Ok(false);
        }
    }
    let current: Vec<_> = home.ancestors().collect();
    let recorded: Vec<_> = prior.ancestors().collect();
    if current.len() != recorded.len() {
        return Ok(false);
    }
    for (a, b) in current.into_iter().zip(recorded).rev() {
        if !same_directory(a, b)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn bound(home: &Path, project: &Path, local: Option<&Path>) -> Result<Option<PathBuf>> {
    // A new managed home must not hide a pre-discovery selection or standalone engine.
    if let Ok(default) = discovery::default_home() {
        if !same_directory(home, &default)? && inspect(&default)?.is_some() {
            ensure!(
                !contains_directory(&default, project)? && !contains_directory(project, &default)?,
                "Keep the default Chaldea home separate from the project"
            );
            if let Some(engine) = registered_engine(&default, project)? {
                return Ok(Some(engine));
            }
            let (registry, _) = Registry::read(&default)?;
            if !registry.chaldea_projects_v1.is_empty() {
                let key = local.map(local_key).transpose()?;
                ensure!(
                     registry.find(project).is_none()
                         && !registry.chaldea_projects_v1.iter().any(|r| {
                             r.mode == Mode::Local && key.as_ref().is_some_and(|p| same_path(p, &r.root))
                         }),
                     "Existing selection in {default:?}; use its --home and reconcile before switching"
                 );
            }
        }
    }
    registered_engine(home, project)
}

fn registered_engine(home: &Path, project: &Path) -> Result<Option<PathBuf>> {
    if inspect(home)?.is_none() {
        return Ok(None);
    }
    for dir in project.ancestors() {
        if let Some(engine) = handoff::registered_engine(home, dir)? {
            return Ok(Some(engine));
        }
    }
    Ok(None)
}

pub(crate) struct Selection {
    pub(crate) home: Option<PathBuf>,
    pub(crate) local_source: Option<PathBuf>,
    record: Record,
    preference_only: bool,
}

pub(crate) fn annotate(
    options: &Options,
    original: Option<&[u8]>,
    snippet: &mut String,
) -> Result<()> {
    let (mode, pinned) = if let Some(selection) = &options.selection {
        (selection.record.mode, selection.record.pinned)
    } else {
        let Some(bytes) = original else {
            return Ok(());
        };
        let declaration = Declaration::parse(bytes)?;
        let Some(mode) = declaration.mode else {
            return Ok(());
        };
        ensure!(
            declaration.version.as_ref() == Some(&options.version)
                && same_path(
                    declaration.root.as_ref().unwrap(),
                    options.skills.as_ref().unwrap()
                )
                && (!declaration.registered || options.workflow_host.is_some()),
            "Preserve the selected project and workflow; use chaldea init or update to change it"
        );
        (mode, declaration.pinned)
    };
    let mode = match mode {
        Mode::Global => "global",
        Mode::Local => "local",
    };
    let offset = snippet
        .find(package::END)
        .context("Missing routing block end")?;
    let mut fields = format!("{MODE}{mode}\n");
    if pinned {
        fields.push_str(&format!("{PIN}{}\n", options.version));
    }
    snippet.insert_str(offset, &fields);
    ensure!(
        snippet.trim_end().len() <= 4500,
        "Routing block exceeds 4500 bytes"
    );
    Ok(())
}

impl Selection {
    pub(crate) fn preference_only(&self) -> bool {
        self.preference_only
    }

    pub(crate) fn read_only_skills(&self) -> bool {
        self.preference_only || self.record.mode == Mode::Global
    }

    pub(crate) fn prepare(&self, options: &Options, files: &mut Vec<Change>) -> Result<()> {
        let Some(root) = &self.home else {
            return Ok(());
        };
        distribution::check_home(root)?;
        let project = &options.project;
        ensure!(
            bound(root, project, options.skills.as_deref())?.is_none(),
            "Registered workflow: reconcile before changing the project"
        );
        if options.package.starts_with(root) {
            ensure!(
                options.package == root.join("packages").join(&options.version),
                "Unexpected global source root"
            );
            distribution::verify(root, &options.version)?;
        }
        if self.record.mode == Mode::Global {
            ensure!(
                files
                    .iter()
                    .all(|change| change.path == project.join("AGENTS.md")),
                "Global skill drift: do not repair a shared release from a project"
            );
        }
        let (mut registry, old) = Registry::read(root)?;
        if self.record.mode == Mode::Local {
            let key = local_key(options.skills.as_deref().unwrap())?;
            ensure!(
                same_path(&key, &self.record.root),
                "Local skill destination changed during selection"
            );
            ensure!(
                !registry
                    .chaldea_projects_v1
                    .iter()
                    .any(|r| r.mode == Mode::Local
                        && !same_path(&r.project, project)
                        && same_path(&r.root, &self.record.root)),
                "Local skills already belong to a different project; use separate roots"
            );
        }
        if registry.find(project) == Some(&self.record) {
            return Ok(());
        }
        registry
            .chaldea_projects_v1
            .retain(|r| !same_path(&r.project, project));
        registry.chaldea_projects_v1.push(self.record.clone());
        let bytes = serde_json::to_vec_pretty(&registry)?;
        ensure!(bytes.len() <= 1024 * 1024, "Project registry too large");
        files.push(Change {
            path: root.join("projects.json"),
            old,
            new: Some(bytes),
            #[cfg(unix)]
            install_mode: Some(std::os::unix::fs::PermissionsExt::from_mode(0o600)),
            #[cfg(not(unix))]
            install_mode: None,
            retired_parent: None,
        });
        Ok(())
    }
}

fn choose_mode(recommended: Mode, global: bool, out: &mut dyn Write) -> Result<Option<Mode>> {
    let message = if global {
        "Use [g]lobal / [l]ocal / [k]eep unchanged?"
    } else {
        "Use [l]ocal / [k]eep unchanged?"
    };
    writeln!(out, "Recommended: {recommended:?}")?;
    match ask(out, message)?.as_str() {
        "g" | "global" if global => Ok(Some(Mode::Global)),
        "l" | "local" => Ok(Some(Mode::Local)),
        "" | "k" | "keep" => Ok(None),
        _ => bail!("Unknown selection; no changes made"),
    }
}

impl Request<'_> {
    pub(super) fn project(
        &self,
        project: &Path,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> Result<u8> {
        let root_version = self.versions.last();
        let doctor = self.command == "doctor";
        let structured = self.args.get_flag("json");
        if doctor && !structured {
            writeln!(
                out,
                "CLI {CLI_VERSION}; private root {:?}, newest release {}.",
                self.root,
                root_version.map_or("none", String::as_str)
            )?;
        }
        match self.project_plan(project, out, err) {
            Err(error) if doctor && structured => {
                writeln!(
                    out,
                    "{}",
                    json!({"project":project,"home":self.root,"mode":null,"installed_version":null,
                    "cli_version":CLI_VERSION,"root_version":root_version,"global_versions":self.versions,
                    "compatibility":"hold","content_verified":false,"recommendation":"hold",
                    "error":format!("{error:#}"),"exit":2})
                )?;
                Ok(2)
            }
            result => result,
        }
    }

    fn project_plan(&self, project: &Path, out: &mut dyn Write, err: &mut dyn Write) -> Result<u8> {
        ensure!(
            inspect(project)?.is_some_and(|m| m.is_dir()),
            "Not a project directory: {project:?}"
        );
        ensure!(
            !contains_directory(&self.root, project)? && !contains_directory(project, &self.root)?,
            "Keep the private Chaldea home separate from the project"
        );
        if self.discovered {
            discovery::outside(project)?;
        }
        let mut declaration = Declaration::read(project)?;
        let (registry, _) = Registry::read(&self.root)?;
        let previous = registry.find(project);
        let home = selection_home(&self.root, previous)?;
        if self.args.get_flag("projects") {
            ensure!(
                previous.is_some(),
                "Project registration changed; review the inventory again"
            );
        }
        let target = self.value("target").unwrap_or("agents");
        let claude = target == "claude"
            || (self.value("target").is_none()
                && declaration
                    .root
                    .as_ref()
                    .is_some_and(|p| same_path(p, &project.join(".claude").join("skills"))));
        let harness = self
            .value("harness")
            .unwrap_or(if claude { "portable" } else { "omp" });
        ensure!(
            harness != "native",
            "Native plugin detected: use the approved plugin procedure, not portable init"
        );
        let custom = path(&self.args, "skills-dir")?;
        let local = custom.clone().unwrap_or_else(|| {
            project
                .join(if claude { ".claude" } else { ".agents" })
                .join("skills")
        });
        if declaration.mode != Some(Mode::Global) {
            if let Some(expected) = &declaration.root {
                ensure!(same_path(expected, &local), "Custom or shared skill root detected. Confirm the actual root with --skills-dir; never infer it from project text");
            }
        }
        ensure!(
            !contains_directory(&self.root, &local)?
                && !contains_directory(&local, &self.root)?
                && !contains_directory(&local, project)?,
            "Unsafe local skill destination"
        );
        if custom.is_some() && !contains_directory(project, &local)? {
            bail!("External or shared --skills-dir: preserve this installation with the direct portable procedure");
        }
        if custom.is_some() {
            ensure!(
                !local
                    .components()
                    .any(|c| c.as_os_str().eq_ignore_ascii_case(".git")),
                "Never install skills in Git metadata"
            );
        }
        let (local_version, local_count) = installed(&local)?;
        if custom.is_none() && self.value("target").is_none() && declaration.root.is_none() {
            let alternate = project.join(".claude/skills");
            ensure!(
                installed(&alternate)?.0.is_none(),
                "Ambiguous skill root: found Chaldea at {alternate:?} without a selected root. Confirm --target agents or --target claude"
            );
        }
        let current_mode = declaration.mode.or_else(|| {
            (local_version.is_some() || declaration.root.is_some()).then_some(Mode::Local)
        });
        let mut active_version = local_version.as_deref();
        let mut skill_count = local_count;
        if current_mode == Some(Mode::Global) {
            let version = declaration
                .version
                .as_deref()
                .context("Missing global version")?;
            let actual = home.join("packages").join(version).join("portable");
            ensure!(
                declaration
                    .root
                    .as_ref()
                    .is_some_and(|p| same_path(&actual, p)),
                "Global root mismatch: check --home and the selected installation"
            );
            active_version = if self.versions.iter().any(|v| v == version) {
                skill_count = distribution::verify(home, version)?;
                Some(version)
            } else {
                skill_count = 0;
                None
            };
        }
        if let (Some(declared), Some(active)) = (declaration.version.as_deref(), active_version) {
            ensure!(declared == active, "Project declares {declared} but installed skills are {active}; reconcile before changing versions");
        }
        let current = active_version.or(declaration.version.as_deref());
        if let Some(old) = previous {
            // An unconverted local installation can be pinned without rewriting its old routing.
            if declaration.mode.is_none() && old.mode == Mode::Local {
                declaration.pinned = old.pinned;
            }
            ensure!(current_mode == Some(old.mode) && current == Some(&old.version) && old.pinned == declaration.pinned,
                "Project selection differs from registration; reconcile the project and its saved selection");
            let expected = if old.mode == Mode::Global {
                declaration.root.clone().unwrap()
            } else {
                local_key(&local)?
            };
            ensure!(
                same_path(&expected, &old.root),
                "Registered skill root changed; verify the actual scope"
            );
        }
        let global = self.versions.last().map(String::as_str);
        let source_version = self
            .source
            .as_ref()
            .map(|root| -> Result<String> {
                let v = String::from_utf8(package::required(&root.join("VERSION"))?)?
                    .trim()
                    .to_owned();
                ensure!(
                    handoff::valid_version(&v),
                    "Invalid supplied package VERSION"
                );
                Ok(v)
            })
            .transpose()?;
        let latest = global
            .into_iter()
            .chain(source_version.as_deref())
            .max_by(|a, b| compare_versions(a, b));
        let compatible = harness == "omp" && !claude;
        let available = compatible
            && global.is_some_and(|v| current.is_none_or(|c| !compare_versions(v, c).is_lt()));
        let recommended =
            current_mode.unwrap_or(if available { Mode::Global } else { Mode::Local });
        let reason = match current_mode {
            Some(Mode::Local) => "Keep the existing local installation independent",
            Some(Mode::Global) => "Keep this project's selected shared release",
            None if available => "Reuse the shared release without copying skills",
            _ if global.is_none() => {
                "No shared release: install globally first or supply a verified local package"
            }
            _ => "Use a local copy; no compatible global selection",
        };
        let doctor = self.command == "doctor";
        let structured = self.args.get_flag("json");
        let interactive = self.interactive;
        let mut explicit = self.value("pin").or_else(|| self.value("to"));
        let mut skip = self.value("skip-version");
        let mut defer = self.args.get_flag("until-init");
        let mut preference_only = skip.is_some() || defer;
        let mut pin = self.value("pin").is_some();
        let candidate_for = |mode| if mode == Mode::Global { global } else { latest };
        let deferred = |mode| {
            previous.is_some_and(|r| {
                (r.until_init && self.command != "init")
                    || (r.skip_version.is_some()
                        && r.skip_version.as_deref() == candidate_for(mode))
            })
        };
        let postponed = deferred(recommended);
        let registration = bound(&self.root, project, Some(&local))?;
        let blocked = declaration.registered || registration.is_some();
        let mut report = json!({
            "project":project, "mode":current_mode, "installed_version":active_version,
            "declared_version":declaration.version,"local_version":local_version,
            "global_versions":self.versions, "latest_available":latest,
            "cli_version":CLI_VERSION,"root_version":global,"skill_count":skill_count,
            "loaded_version":null, "pinned":declaration.pinned, "deferred":postponed,
            "recommendation":recommended,"reason":reason,"registered_engine":registration,
             "harness":harness,"home":self.root,"home_discovered":self.discovered,"local_root":local,
            "scope":"this project only","remote_version":null,
            "skip_version":previous.and_then(|r| r.skip_version.as_deref()),
            "until_init":previous.is_some_and(|r| r.until_init)
        });
        if doctor {
            report["content_verified"] = json!(false);
            if let Some(root) = global.filter(|v| *v != CLI_VERSION) {
                let advice = if compare_versions(root, CLI_VERSION).is_gt() {
                    "Root newer than CLI; use the verified launcher from this root"
                } else {
                    "Root older than CLI; keep verified selections until an approved upgrade"
                };
                report["root_advice"] = json!(advice);
                if !structured {
                    writeln!(out, "{advice}.")?;
                }
            }
            if !structured && current_mode.is_some() {
                writeln!(out, "Selected root: {skill_count} canonical skills found.")?;
            }
        }
        if !structured {
            if self.discovered && !doctor {
                writeln!(out, "Verified registered home: {:?}.", self.root)?;
            }
            let location = match current_mode {
                Some(Mode::Local) => "local",
                Some(Mode::Global) => "global",
                None => "uninitialized",
            };
            writeln!(
                out,
                "Project {project:?}: {location} {}; local {}, global {:?}. {reason}.",
                current.unwrap_or("—"),
                local_version.as_deref().unwrap_or("none"),
                self.versions
            )?;
            if declaration.pinned {
                writeln!(
                    out,
                    "Pinned to {}; use --pin VERSION to change it.",
                    current.unwrap_or("unknown")
                )?;
            }
            if postponed {
                writeln!(out,"Upgrade deferred by project preference; use --to VERSION for an explicit upgrade.")?;
            }
            if let Some(source) = source_version
                .as_deref()
                .filter(|v| global.is_none_or(|g| compare_versions(v, g).is_gt()))
            {
                writeln!(out,"Supplied release {source}: update this local project, or publish separately with update --global before switching.")?;
            }
        }
        if doctor && current_mode == Some(Mode::Global) && !compatible {
            return finish(
                out,
                structured,
                report,
                2,
                "Incompatible harness for the selected global root. Verify OMP support or preview an explicit local switch",
            );
        }
        if doctor && current.is_some_and(|v| compare_versions(v, CLI_VERSION).is_gt()) {
            return finish(
                out,
                structured,
                report,
                2,
                "Selected release is newer than this CLI. Use its matching verified manager",
            );
        }
        if blocked {
            return finish(out,structured,report,2,"Registered workflow: preserve the engine, checkpoint and budgets; reconcile before switching");
        }
        if current_mode.is_none() && declaration.version.is_some() {
            return finish(out,structured,report,2,"Version declaration without portable installation evidence. Reconcile native or source ownership before portable setup");
        }
        if current_mode == Some(Mode::Global) && active_version.is_none() {
            return finish(
                out,
                structured,
                report,
                2,
                "Selected shared release is missing. Restore the approved package before switching",
            );
        }
        if let (Some(active), Some(candidate)) = (current, latest) {
            if compare_versions(active, candidate).is_gt() {
                return finish(
                    out,
                    structured,
                    report,
                    2,
                    "Keep the newer project version; no automatic downgrade",
                );
            }
        }
        if latest.is_none() {
            return finish(
                out,
                structured,
                report,
                1,
                "Use a verified package to install --global or supply --from for local init",
            );
        }
        if self.command == "update" {
            ensure!(
                current_mode.is_some(),
                "Uninitialized project; use init first"
            );
        }
        let mut mode = match self.value("use") {
            Some("local") => Mode::Local,
            Some("global") => Mode::Global,
            _ if interactive
                && !preference_only
                && !postponed
                && !self.args.get_flag("projects")
                && (self.command == "init"
                    || (available
                        && current
                            .zip(latest)
                            .is_some_and(|(a, b)| compare_versions(a, b).is_lt()))) =>
            {
                let Some(choice) = choose_mode(recommended, available, out)? else {
                    return Ok(1);
                };
                choice
            }
            _ => recommended,
        };
        let candidate = candidate_for(mode);
        let postponed = deferred(mode);
        let answer;
        if let Some((active, next)) = current.zip(candidate).filter(|(a, b)| {
            interactive
                && !preference_only
                && !postponed
                && explicit.is_none()
                && !declaration.pinned
                && compare_versions(a, b).is_lt()
        }) {
            writeln!(
                out,
                "Version {active} → {next}. Pin, skip or defer keeps the current location."
            )?;
            answer = ask(out,"[u]pgrade / [p]in current / [s]kip release / [d]efer until init / X.Y.Z / [k]eep unchanged?")?;
            match answer.as_str() {
                "u" | "upgrade" => (),
                "p" | "pin" => {
                    explicit = Some(active);
                    pin = true;
                }
                "s" | "skip" => {
                    skip = Some(next);
                    preference_only = true;
                }
                "d" | "defer" => {
                    defer = true;
                    preference_only = true;
                }
                "" | "k" | "keep" => return Ok(1),
                v if handoff::valid_version(v) => explicit = Some(v),
                _ => bail!("Unknown version choice; no changes made"),
            }
            if preference_only || pin {
                mode = current_mode.context("No installation to preserve")?;
            }
        }
        let keep = doctor || preference_only || declaration.pinned || postponed;
        let selected = explicit
            .or(if keep { current } else { None })
            .or(candidate)
            .context("No matching global package: install a verified global release first")?;
        if declaration.pinned && self.value("pin").is_none() {
            ensure!(
                current == Some(selected),
                "Pinned release: explicitly change --pin to upgrade"
            );
        }
        if let Some(installed) = current {
            refuse_downgrade(installed, selected, project.display())?;
        }
        if let Some(old) = previous {
            refuse_downgrade(&old.version, selected, "project registry")?;
        }
        if preference_only {
            ensure!(
                current_mode.is_some() && current.is_some() && global.is_some(),
                "Deferral requires an installed project and a managed home"
            );
            if let Some(skipped) = skip {
                ensure!(
                    Some(skipped) == candidate
                        && compare_versions(skipped, current.unwrap()).is_gt(),
                    "Skip only the newest available upgrade"
                );
            }
        }
        if mode == Mode::Global {
            ensure!(
                compatible,
                "This harness cannot select a versioned global root; use local or native setup"
            );
            ensure!(
                custom.is_none() || current_mode == Some(Mode::Local),
                "A global selection cannot use a custom local root"
            );
        }
        let shared = self.versions.iter().any(|v| v == selected);
        if !shared
            && source_version.as_deref() != Some(selected)
            && mode == Mode::Local
            && current_mode == Some(mode)
            && local_version.as_deref() == Some(selected)
            && global.is_some()
            && (postponed || declaration.pinned || (pin && declaration.mode.is_none()))
        {
            preference_only = true;
        }
        let local_source = self
            .source
            .as_ref()
            .filter(|_| mode == Mode::Local && source_version.as_deref() == Some(selected));
        let package = if shared {
            home.join("packages").join(selected)
        } else if let Some(source) = local_source {
            source.clone()
        } else if preference_only {
            home.join("packages").join(global.unwrap())
        } else {
            return finish(out,structured,report,1,"Selected release unavailable locally. Supply its verified package or install it globally; no fallback");
        };
        let skills = if mode == Mode::Global {
            package.join("portable")
        } else {
            local
        };
        if mode == Mode::Local {
            ensure!(
                !contains_directory(&skills, &package)?
                    && (same_path(&package, project) || !contains_directory(&package, &skills)?),
                "Package and skill destination must be separate"
            );
        }
        let args = [
            OsString::from("--project"),
            project.as_os_str().to_owned(),
            OsString::from("--skills-dir"),
            skills.clone().into_os_string(),
        ];
        let mut options = Options::parse(&package, args)?;
        ensure!(
            preference_only || options.version == selected,
            "Package VERSION changed before selection"
        );
        let pinned = declaration.pinned || pin;
        let record = Record {
            project: project.to_owned(),
            version: selected.into(),
            mode,
            root: if mode == Mode::Local {
                local_key(&skills)?
            } else {
                skills.clone()
            },
            pinned,
            skip_version: skip
                .or_else(|| {
                    previous
                        .and_then(|r| r.skip_version.as_deref())
                        .filter(|v| {
                            explicit.is_none() && !defer && compare_versions(selected, v).is_lt()
                        })
                })
                .map(str::to_owned),
            until_init: defer
                || (self.command != "init"
                    && explicit.is_none()
                    && previous.is_some_and(|r| r.until_init)),
        };
        options.selection = Some(Selection {
            home: (global.is_some()
                || self.args.contains_id("home")
                || !registry.chaldea_projects_v1.is_empty())
            .then(|| home.to_owned()),
            local_source: local_source
                .filter(|source| shared && !doctor && !preference_only && *source != &package)
                .cloned(),
            record,
            preference_only,
        });
        let plan = options.plan()?;
        let pending = !plan.is_empty();
        if doctor && !preference_only && current_mode == Some(Mode::Local) {
            let missing: Vec<_> = plan
                .files
                .iter()
                .filter(|c| c.old.is_none() && c.path.starts_with(&skills))
                .map(|c| &c.path)
                .collect();
            if !missing.is_empty() {
                report["compatibility"] = json!("incomplete");
                report["missing"] = json!(missing);
                if !structured {
                    writeln!(
                        out,
                        "Incomplete local inventory; preview repair with update --check."
                    )?;
                }
            }
        }
        let mut changes: Vec<_> = plan.files.iter().map(|c| &c.path).collect();
        if let Some(m) = &plan.migration {
            changes.push(&m.destination);
        }
        report["target_version"] = json!(selected);
        report["target_mode"] = json!(mode);
        report["skills_root"] = json!(skills);
        report["changes"] = json!(changes);
        report["restart_required"] = json!(pending && !preference_only);
        report["backups"] = json!(plan
            .files
            .iter()
            .filter(|c| c.old.is_some())
            .map(|c| &c.path)
            .collect::<Vec<_>>());
        report["preference_only"] = json!(preference_only);
        if compatible && !preference_only {
            report["omp_args"] = json!(["--no-skills", "--skill", skills]);
        }
        if !structured {
            writeln!(
                out,
                "Target: {mode:?} {selected} at {skills:?}. Projects affected: this one only."
            )?;
            if compatible && !preference_only {
                writeln!(
                    out,
                    "For unambiguous OMP discovery, select this trusted directory (disables other automatic skills); arguments: {}",
                    report["omp_args"]
                )?;
            }
            for change in &plan.files {
                writeln!(
                    out,
                    "{}: {:?}",
                    if change.old.is_some() {
                        "BACKUP_AND_CHANGE"
                    } else {
                        "CREATE"
                    },
                    change.path
                )?;
            }
            if let Some(m) = &plan.migration {
                writeln!(
                    out,
                    "Migrate {:?} to {:?}; backup {:?}",
                    m.source, m.destination, m.backup
                )?;
            }
            if preference_only {
                writeln!(out,"Save preference only: pin={pinned}, skip={skip:?}, defer={defer}. No skill changes.")?;
            } else if pending {
                writeln!(out,"Backups preserve replaced files. Restart the harness and verify the loaded skills before use.")?;
            }
        }
        if doctor || self.args.get_flag("check") || structured || !pending {
            options.check = true;
            let code = options.execute(plan, &mut io::sink(), err)?;
            if preference_only {
                report["content_verified"] = json!(false);
                if doctor {
                    return finish(out,structured,report,1,"Preference retained; matching release unavailable for file verification. Supply the exact verified version");
                }
                return finish(
                    out,
                    structured,
                    report,
                    code,
                    if pending {
                        "Preference change pending; files not checked"
                    } else {
                        "Preference retained; files not checked"
                    },
                );
            }
            if doctor {
                report["content_verified"] = json!(code == 0);
            }
            return finish(
                out,
                structured,
                report,
                code,
                if pending {
                    "Changes pending; no writes"
                } else {
                    "Files match. Verify actual loaded skills in a fresh session"
                },
            );
        }
        if !self.confirm(out)? {
            return Ok(1);
        }
        let code = options.execute(plan, out, err)?;
        if code == 0 {
            let after = options.plan()?;
            ensure!(after.is_empty(), "Post-install check detected drift");
        }
        Ok(code)
    }
}

fn finish(
    out: &mut dyn Write,
    structured: bool,
    mut report: Value,
    code: u8,
    message: &str,
) -> Result<u8> {
    if structured {
        report["exit"] = json!(code);
        report["status"] = json!(message);
        if code == 2 {
            report["recommendation"] = json!("hold");
            report["compatibility"] = json!("hold");
        } else if report["compatibility"].is_null() {
            report["compatibility"] = json!(if code != 0 {
                "pending"
            } else if report["pinned"] == true {
                "pinned"
            } else {
                "compatible"
            });
        }
        writeln!(out, "{report}")?;
    } else {
        writeln!(out, "{message}")?;
    }
    Ok(code)
}
