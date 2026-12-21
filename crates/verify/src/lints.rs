use crate::{read_text, sha256, Result};
use std::fs;
use std::path::Path;

// D021: raise budgets only with a recorded decision. D024, D026 and D042 added one leaf each.
const START: &str = "<!-- chaldea:start -->";
const END: &str = "<!-- chaldea:end -->";
const BLOCK_MAX: usize = 4500;
const SKILLS_TOTAL_MAX: usize = 188416;
const SAMPLE_ROOT: &str = "/home/representative-user/.agents/skills/chaldea-root";
pub(crate) const TEMPLATE: &str = "templates/portable-block.md";

pub(crate) fn managed_block_bytes(text: &str, label: &str) -> Result<usize> {
    if text.matches(START).count() != 1 || text.matches(END).count() != 1 {
        return Err(format!(
            "{label}: exactly one Chaldea managed block is required"
        ));
    }
    let start = text.find(START).unwrap();
    let end = text.find(END).unwrap();
    if end < start {
        return Err(format!("{label}: managed markers are out of order"));
    }
    let size = end + END.len() - start;
    if size > BLOCK_MAX {
        return Err(format!("{label}: managed block is {size} UTF-8 bytes; ceiling is {BLOCK_MAX} (D021). Move detail to the canonical leaf skill."));
    }
    Ok(size)
}

pub(crate) fn installer_block(root: &Path, version: &str, skill_root: &str) -> Result<String> {
    let template =
        fs::read_to_string(root.join(TEMPLATE)).map_err(|e| format!("{TEMPLATE}: {e}"))?;
    if template.contains('\r')
        || !template.contains("{version}")
        || !template.contains("{skill_root}")
    {
        return Err(format!(
            "{TEMPLATE}: expected LF text with {{version}} and {{skill_root}} placeholders"
        ));
    }
    Ok(template
        .replace("{version}", version)
        .replace("{skill_root}", &serde_json::to_string(skill_root).unwrap()))
}

fn description(name: &str, raw: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(raw).map_err(|e| format!("{name}: {e}"))?;
    let front = regex!(r#"\A---\nname: [a-z0-9-]+\ndescription: ("[^\n]+")\n"#)
        .captures(text)
        .ok_or_else(|| format!("{name}: description line is missing"))?;
    let description: String =
        serde_json::from_str(&front[1]).map_err(|e| format!("{name}: {e}"))?;
    let limit = match name {
        "investigate" => 100, // D020: omp's verbatim display limit
        "plan" => 360,        // D019: reviewed Deft ordering clause
        _ => 256,
    };
    let len = description.chars().count();
    if len > limit {
        return Err(format!(
            "{name}: description is {len} characters; ceiling is {limit} (D021)"
        ));
    }
    Ok(())
}

pub(crate) fn meta_lints(root: &Path, names: &[String]) -> Vec<String> {
    let version = match read_text(&root.join("VERSION")) {
        Ok(version) => version,
        Err(e) => return vec![format!("D021 prose budgets need VERSION: {e}")],
    };
    let mut errors = Vec::new();
    for (label, block) in [
        ("AGENTS.md", read_text(&root.join("AGENTS.md"))),
        (
            "install.sh snippet",
            installer_block(root, version.trim(), SAMPLE_ROOT),
        ),
    ] {
        if let Err(e) = block.and_then(|text| managed_block_bytes(&text, label)) {
            errors.push(e);
        }
    }
    let mut total = 0;
    for name in names {
        let path = root.join("skills").join(name).join("SKILL.md");
        let raw = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let size = raw.len();
        total += size;
        let limit = match name.as_str() {
            "run" | "route" | "init" | "context" | "discover" | "update" => 28672,
            _ => 8192,
        };
        if size > limit {
            errors.push(format!(
                "{name}: SKILL.md is {size} UTF-8 bytes; ceiling is {limit} (D021)"
            ));
        }
        if let Err(e) = description(name, &raw) {
            errors.push(e);
        }
    }
    if total > SKILLS_TOTAL_MAX {
        errors.push(format!(
            "All skills total {total} UTF-8 bytes; ceiling is {SKILLS_TOTAL_MAX} (D021)"
        ));
    }
    errors
}

pub(crate) const WORKFLOW: &str = "docs/workflow.md";
pub(crate) const MODEL: &str = "formal/ChaldeaFormal/Run.lean";

pub(crate) fn formal_sync(root: &Path) -> Result<String> {
    let text = read_text(&root.join(WORKFLOW))?;
    let mut blocks = regex!(r"(?ms)^```mermaid\n(stateDiagram-v2\n.*?)^```$").captures_iter(&text);
    let block = blocks
        .next()
        .filter(|_| blocks.next().is_none())
        .ok_or_else(|| {
            format!("{WORKFLOW}: exactly one mermaid stateDiagram-v2 block is required (D022)")
        })?;
    let digest = sha256(block[1].as_bytes());
    let model = read_text(&root.join(MODEL))?;
    let recorded: Vec<_> = regex!(r"workflow-diagram-sha256: ([0-9a-f]{64})")
        .captures_iter(&model)
        .map(|m| m.get(1).unwrap().as_str())
        .collect();
    if recorded != [digest.as_str()] {
        let found = if recorded.is_empty() {
            "no".to_owned()
        } else {
            format!("['{}']", recorded.join("', '"))
        };
        return Err(format!("{MODEL} records {found} workflow-diagram-sha256, but the {WORKFLOW} stateDiagram is {digest}. Update the model, its theorems and the recorded hash together (D022)."));
    }
    Ok(digest)
}
