use crate::links::{decode, links, local_parts};
use crate::{read_json, read_text, Result};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

const OWNER: &str = "<!-- chaldea:managed-skill:v1 -->";
// Added after 0.4.0: these have no caldea-<name> equivalent.
const POST_LEGACY: [&str; 7] = [
    "discover",
    "harness",
    "optimize",
    "persistent",
    "ratchet",
    "ruminate",
    "meditate",
];

pub(crate) fn catalog(root: &Path) -> Result<Vec<String>> {
    let mut data: Value = read_json(&root.join("skills/catalog.json"))?;
    if !data
        .as_object()
        .is_some_and(|o| o.len() == 2 && o.contains_key("skills") && o.contains_key("legacy"))
    {
        return Err("Catalog must contain only the unversioned skills and legacy mappings.".into());
    }
    let invalid = "Catalog must contain twenty-six unique, safe canonical skill names.";
    let names: Vec<String> = serde_json::from_value(data["skills"].take()).map_err(|_| invalid)?;
    if names.len() != 26
        || names
            .iter()
            .any(|s| !regex!(r"^[a-z][a-z0-9-]*$").is_match(s))
        || names.iter().collect::<HashSet<_>>().len() != names.len()
    {
        return Err(invalid.into());
    }
    let mut legacy = json!({"milestone-loop": "run", "i-have-adhd": "respond"});
    for name in &names {
        if !POST_LEGACY.contains(&name.as_str()) {
            legacy[format!("caldea-{name}")] = json!(name);
        }
    }
    if data["legacy"] != legacy
        || ["run", "route", "init", "respond", "update"]
            .iter()
            .chain(&POST_LEGACY)
            .any(|entry| !names.iter().any(|n| n == entry))
    {
        return Err("Catalog legacy mappings or required entry points do not match.".into());
    }
    Ok(names)
}

fn frontmatter(skill: &str, name: &str, version: &str) -> Result<()> {
    let header = regex!(
        r#"\A---\nname: ([a-z0-9-]+)\ndescription: ("[^\n]+")\nmetadata: (\{[^\n]+\})\n---\n<!-- chaldea:managed-skill:v1 -->\n"#
    );
    let front = header
        .captures(skill)
        .filter(|m| &m[1] == name)
        .ok_or_else(|| format!("{name}: exact frontmatter or managed owner marker is missing"))?;
    let description: String =
        serde_json::from_str(&front[2]).map_err(|e| format!("{name}: {e}"))?;
    let metadata: Value = serde_json::from_str(&front[3]).map_err(|e| format!("{name}: {e}"))?;
    if description.trim().is_empty() {
        return Err(format!(
            "{name}: description must be a nonempty JSON-compatible string"
        ));
    }
    if metadata != json!({"version": version}) {
        return Err(format!("{name}: metadata.version does not match VERSION"));
    }
    if skill.matches(OWNER).count() != 1 {
        return Err(format!("{name}: duplicate managed owner marker"));
    }
    Ok(())
}

pub(crate) fn check(root: &Path, names: &[String]) -> Result<()> {
    let version = read_text(&root.join("VERSION"))?;
    let version = version.trim();
    if !regex!(r"^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}$").is_match(version) {
        return Err("Package VERSION is not a valid numeric SemVer release".into());
    }
    let skills = root.join("skills");
    let mut actual = BTreeSet::new();
    let mut portable = HashSet::new();
    for entry in fs::read_dir(&skills).map_err(|e| format!("skills: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let source = entry.path().join("SKILL.md");
        if source.exists() {
            actual.insert(entry.file_name().to_string_lossy().into_owned());
            portable.insert(source.canonicalize().map_err(|e| e.to_string())?);
        }
    }
    let expected = names.iter().cloned().collect();
    if actual != expected {
        let diff: Vec<_> = actual
            .symmetric_difference(&expected)
            .map(|s| format!("'{s}'"))
            .collect();
        return Err(format!(
            "Canonical source skill inventory mismatch: [{}]",
            diff.join(", ")
        ));
    }
    let license = skills.join("respond/LICENSE");
    portable.insert(
        license
            .canonicalize()
            .map_err(|e| format!("{}: {e}", license.display()))?,
    );
    for name in names {
        let directory = skills.join(name);
        let source = directory.join("SKILL.md");
        let skill =
            fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        frontmatter(&skill, name, version)?;
        for target in links(&skill)? {
            if let Some((file, _)) = local_parts(&target) {
                if !file.is_empty()
                    && !directory
                        .join(decode(file).as_ref())
                        .canonicalize()
                        .is_ok_and(|p| portable.contains(&p))
                {
                    return Err(format!(
                        "{name}: relative link unavailable in portable installation: {target}"
                    ));
                }
            }
        }
    }
    for directory in [".claude-plugin", ".cursor-plugin"] {
        let manifest: Value = read_json(&root.join(directory).join("plugin.json"))?;
        if manifest["name"] != "chal"
            || manifest["version"] != version
            || manifest["skills"] != "./skills/"
            || manifest["repository"] != "https://github.com/tipsy-kereru/chaldea"
        {
            return Err(format!(
                "{directory}/plugin.json: name/version/skills/repository mismatch"
            ));
        }
    }
    Ok(())
}
