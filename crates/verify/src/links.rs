use crate::{read_text, Result};
use percent_encoding::percent_decode_str;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// Fences use the opening delimiter as a backreference, unsupported by Rust regex.
fn prose(text: &str) -> Cow<'_, str> {
    let mut output = String::new();
    let mut rest = text;
    let mut end = 0;
    for opening in regex!(r"(?m)^(`{3,}|~{3,})[^\n]*\n").captures_iter(text) {
        let start = opening.get(0).unwrap();
        if start.start() < end {
            continue;
        }
        let body = &text[start.end() - 1..];
        let delimiter = &opening[1];
        // Greedy opening runs may backtrack to a shorter (at least three) closing run.
        let mut best = 2;
        let mut closing = None;
        for candidate in regex!(r"(?m)^(`{3,}|~{3,})").find_iter(body) {
            if candidate.len() > best && candidate.as_str().as_bytes()[0] == delimiter.as_bytes()[0]
            {
                best = candidate.len();
                closing = Some(candidate.start());
                if best >= delimiter.len() {
                    break;
                }
            }
        }
        if let Some(close) = closing {
            output.push_str(&text[end..start.start()]);
            let closing = &body[close..];
            rest = closing.find('\n').map_or("", |i| &closing[i..]);
            end = text.len() - rest.len();
        }
    }
    if end == 0 {
        return Cow::Borrowed(text);
    }
    output.push_str(rest);
    Cow::Owned(output)
}

pub(crate) fn links(text: &str) -> Result<Vec<String>> {
    let prose = prose(text);
    let text = regex!(r"`[^`\n]+`").replace_all(&prose, "");
    let inline = regex!(r#"!?\[[^\]\n]*\]\((<[^>]+>|[^\s)]+)(?:\s+["'][^\n]*?["'])?\)"#);
    let mut targets: Vec<_> = inline
        .captures_iter(&text)
        .map(|m| m[1].trim_matches(['<', '>']).to_owned())
        .collect();
    // A repeated definition replaces its target without changing traversal order.
    let mut definitions = HashMap::new();
    for definition in regex!(r"(?m)^\s*\[([^\]]+)\]:\s*(\S+)").captures_iter(&text) {
        let (_, [key, target]) = definition.extract();
        let index = *definitions.entry(key).or_insert(targets.len());
        let target = target.trim_matches(['<', '>']).to_owned();
        if index == targets.len() {
            targets.push(target);
        } else {
            targets[index] = target;
        }
    }
    for reference in regex!(r"\[([^\]\n]+)\]\[([^\]\n]*)\]").captures_iter(&text) {
        let (_, [label, key]) = reference.extract();
        let actual = if key.is_empty() { label } else { key };
        if !definitions.contains_key(actual) {
            return Err(format!("Undefined reference link: {actual}"));
        }
    }
    Ok(targets)
}

fn anchors(text: &str) -> HashSet<String> {
    let mut anchors = HashSet::new();
    let mut counts = HashMap::new();
    for line in text.lines() {
        if let Some(heading) = regex!(r"^#{1,6}\s+(.+)").captures(line) {
            let value = regex!(r"<[^>]+>").replace_all(&heading[1], "");
            let value = regex!(r"[^\p{L}\p{N}_\-\s]")
                .replace_all(&value.trim().to_lowercase(), "")
                .replace(' ', "-");
            let suffix = counts.entry(value.clone()).or_insert(0);
            anchors.insert(if *suffix == 0 {
                value
            } else {
                format!("{value}-{suffix}")
            });
            *suffix += 1;
        }
    }
    for m in regex!(r#"(?:id|name)=["']([^"']+)"#).captures_iter(text) {
        anchors.insert(m[1].to_owned());
    }
    anchors
}

// Keep the encoded path intact until after splitting; %23 and %3F belong to the filename.
pub(crate) fn local_parts(target: &str) -> Option<(&str, &str)> {
    let target = target.trim_start_matches(|c: char| c <= ' ');
    if regex!(r"^(?:[a-zA-Z][a-zA-Z0-9+.\-]*:|//[^/?#])").is_match(target) {
        return None;
    }
    let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
    Some((path.split('?').next().unwrap(), fragment))
}

pub(crate) fn decode(value: &str) -> Cow<'_, str> {
    percent_decode_str(value).decode_utf8_lossy()
}

#[derive(Default)]
pub(crate) struct LinkChecker {
    anchors: HashMap<PathBuf, HashSet<String>>,
}

impl LinkChecker {
    pub(crate) fn check(&mut self, root: &Path, path: &Path, base: Option<&Path>) -> Result<usize> {
        let source = read_text(path)?;
        let relative = path.strip_prefix(root).unwrap_or(path).display();
        let mut count = 0;
        for target in links(&source)? {
            let Some((file, fragment)) = local_parts(&target) else {
                continue;
            };
            if file.starts_with('/') {
                return Err(format!(
                    "Absolute filesystem link in distribution docs: {}: {target}",
                    path.display()
                ));
            }
            let destination = if file.is_empty() {
                path.to_owned()
            } else {
                base.unwrap_or_else(|| path.parent().unwrap())
                    .join(decode(file).as_ref())
            };
            if !destination.exists() {
                return Err(format!("Broken relative link: {relative} -> {target}"));
            }
            if !fragment.is_empty() && destination.extension().is_some_and(|ext| ext == "md") {
                let values = match self.anchors.entry(destination) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let values = if file.is_empty() {
                            anchors(&source)
                        } else {
                            anchors(&read_text(e.key())?)
                        };
                        e.insert(values)
                    }
                };
                if !values.contains(decode(fragment).as_ref()) {
                    return Err(format!("Broken anchor: {relative} -> {target}"));
                }
            }
            count += 1;
        }
        Ok(count)
    }
}
