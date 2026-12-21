use crate::verification::digest;
use anyhow::{bail, ensure, Result};
use chaldea_settings::handoff::open_regular;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};
use uuid::Uuid;

const MAX_FRAMES: usize = 32;
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FRAME_BYTES: u64 = 64 * 1024 * 1024;

pub(super) struct Run<'a> {
    pub invocation: String,
    pub started: SystemTime,
    fresh_since: SystemTime,
    revision: &'a str,
    check: &'a str,
    directory: PathBuf,
    require_reopen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceOutcome {
    Pass,
    Fail(&'static str),
    Blocked(&'static str),
}

impl EvidenceOutcome {
    /// Merge outcomes with strict fail-closed precedence: Fail > Blocked > Pass.
    /// A visual pass can never override a mechanical or focus failure.
    pub(crate) fn merge(self, next: Self) -> Self {
        match (self, next) {
            (Self::Fail(r), _) => Self::Fail(r),
            (_, Self::Fail(r)) => Self::Fail(r),
            (Self::Blocked(r), _) => Self::Blocked(r),
            (_, Self::Blocked(r)) => Self::Blocked(r),
            (Self::Pass, Self::Pass) => Self::Pass,
        }
    }
}

#[derive(Deserialize)]
struct Receipt {
    invocation: String,
    revision: String,
    check: String,
    #[serde(flatten)]
    result: Observation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameRecord {
    frame_id: String,
    step_id: String,
    phase: String,
    file: String,
    media_type: String,
    sha256: String,
    capture_time: String,
}

impl FrameRecord {
    fn result(&self) -> bool {
        matches!(self.phase.as_str(), "after" | "reopen")
    }
}

struct Captures {
    target_id: String,
    target_pid: Option<u32>,
    target_window_id: Option<String>,
    first: DateTime<Utc>,
    last: DateTime<Utc>,
    frames: Vec<FrameRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VisualCriterion {
    criterion_id: String,
    frame_refs: Vec<String>,
    observation: String,
    verdict: String,
}

// A malformed neighboring criterion cannot erase a separately bound defect.
#[derive(Deserialize)]
#[serde(untagged)]
enum Criterion {
    Record(VisualCriterion),
    Invalid(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Observation {
    Console {
        errors: u32,
    },
    Browser {
        passed: u32,
        failed: u32,
        screenshot_sha256: String,
    },
    Request {
        method: String,
        status: u16,
        response_sha256: String,
    },
    Cli {
        exit_code: i32,
        stdout_sha256: String,
        file_sha256: Option<String>,
    },
    Trace {
        transitions: u32,
        violations: u32,
    },
    Frames {
        target_id: String,
        target_pid: Option<u32>,
        target_window_id: Option<String>,
        frames: Vec<FrameRecord>,
    },
    Focus {
        target_id: Option<String>,
        platform: String,
        tool: String,
        tool_version: String,
        delivery_mode: String,
        target_pid: Option<u32>,
        target_window_id: Option<String>,
        continuous_observer: bool,
        observer_reliable: bool,
        focus_stolen: bool,
        wrong_window: bool,
        focus_events_count: u32,
        started_at: String,
        ended_at: String,
    },
    Visual {
        model: String,
        model_version: String,
        rubric_version: String,
        network_isolated: bool,
        tools_disabled: bool,
        redacted_inputs_only: bool,
        criteria: Vec<Criterion>,
    },
}

fn hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn safe_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', ':', '\0'])
        && !matches!(name, "." | "..")
        && !name.chars().any(char::is_control)
}

fn clean_text(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

fn clean_id(s: &str) -> bool {
    s.len() <= 128 && clean_text(s)
}

fn timestamp(s: &str) -> Result<DateTime<Utc>> {
    ensure!(s.len() <= 64, "Invalid timestamp");
    Ok(DateTime::parse_from_rfc3339(s)?.with_timezone(&Utc))
}

// Check the PNG framing; the approved browser/UI driver attests the rendered bytes.
fn png(data: &[u8]) -> bool {
    let Some(mut rest) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    if !rest.starts_with(b"\0\0\0\rIHDR")
        || rest.len() < 25
        || rest[8..12] == [0; 4]
        || rest[12..16] == [0; 4]
    {
        return false;
    }
    rest = &rest[25..];
    let mut image = false;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        if len > rest.len() - 12 {
            return false;
        }
        match &rest[4..8] {
            b"IDAT" => image |= len > 0,
            b"IEND" => return image && len == 0 && rest.len() == 12,
            b"IHDR" => return false,
            _ => (),
        }
        rest = &rest[len + 12..];
    }
    false
}

impl<'a> Run<'a> {
    pub fn begin(
        cmd: &mut Command,
        host: &Path,
        revision: &'a str,
        check: &'a str,
        artifacts: bool,
    ) -> Result<Self> {
        let invocation = Uuid::new_v4().to_string();
        let directory = host.join(format!("verify-{invocation}"));
        let started = SystemTime::now();
        let mut fresh_since = started;
        if artifacts {
            // Never reuse an earlier directory, including on retry or collision.
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(&directory)?;
            }
            #[cfg(windows)]
            fs::create_dir(&directory)?;
            // Compare against the filesystem's own clock tick for fast drivers.
            fresh_since = started.min(directory.metadata()?.modified()?);
            cmd.env("CHALDEA_ARTIFACT_DIR", &directory);
        }
        cmd.env("CHALDEA_INVOCATION", &invocation)
            .env("CHALDEA_REVISION", revision)
            .env("CHALDEA_CHECK", check);
        Ok(Self {
            invocation,
            started,
            fresh_since,
            revision,
            check,
            require_reopen: false,
            directory,
        })
    }

    pub(super) fn require_reopen(&mut self) {
        self.require_reopen = true;
    }

    fn read_fresh(&self, name: &str, limit: u64, end: SystemTime) -> Result<(Vec<u8>, String)> {
        ensure!(safe_filename(name), "Unsafe artifact filename");
        let file = open_regular(&self.directory.join(name))?;
        let meta = file.metadata()?;
        ensure!(
            meta.len() <= limit && (self.fresh_since..=end).contains(&meta.modified()?),
            "Stale or oversized evidence"
        );
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 == meta.len(), "Evidence changed");
        let sha = digest(&bytes);
        Ok((bytes, sha))
    }

    fn read_frame(&self, frame: &FrameRecord, end: SystemTime, remaining: &mut u64) -> Result<()> {
        let (bytes, sha) = self.read_fresh(&frame.file, MAX_IMAGE_BYTES.min(*remaining), end)?;
        ensure!(png(&bytes) && sha == frame.sha256, "Invalid frame image");
        *remaining -= bytes.len() as u64;
        Ok(())
    }

    pub fn collect(
        &self,
        required: &[String],
        end: SystemTime,
        desktop: bool,
    ) -> Result<(
        Vec<Value>,
        EvidenceOutcome,
        EvidenceOutcome,
        EvidenceOutcome,
    )> {
        use EvidenceOutcome::{Blocked, Fail, Pass};

        let mut refs = Vec::with_capacity(required.len());
        // Consume each exact directory entry once, including on case-insensitive filesystems.
        let mut files = fs::read_dir(&self.directory)?
            .take(required.len() + MAX_FRAMES + 1)
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<std::io::Result<BTreeSet<_>>>()?;
        let mut screenshot = None;
        let mut captures: Option<Captures> = None;

        let mut inspect = |kind: &str| -> Result<EvidenceOutcome> {
            let mut outcome = Pass;
            let name = if kind == "screenshot" {
                "screenshot.png".to_owned()
            } else {
                format!("{kind}.json")
            };
            files.remove(std::ffi::OsStr::new(&name));
            let limit = match kind {
                "screenshot" => MAX_IMAGE_BYTES,
                "frames" | "visual" => 256 * 1024,
                _ => 4096,
            };
            let (bytes, sha256) = self.read_fresh(&name, limit, end)?;
            refs.push(json!({
                "kind": kind,
                "ref": format!("verify-{}/{name}", self.invocation),
                "sha256": sha256,
            }));
            if kind == "screenshot" {
                ensure!(png(&bytes), "Invalid screenshot");
                screenshot = Some(sha256);
                return Ok(Pass);
            }

            let receipt: Receipt = serde_json::from_slice(&bytes)?;
            ensure!(
                receipt.invocation == self.invocation
                    && receipt.revision == self.revision
                    && receipt.check == self.check,
                "Unbound evidence"
            );

            match (kind, receipt.result) {
                ("console", Observation::Console { errors }) => {
                    if errors != 0 {
                        outcome = outcome.merge(EvidenceOutcome::Fail("console-errors"));
                    }
                }
                (
                    "e2e",
                    Observation::Browser {
                        passed,
                        failed,
                        screenshot_sha256,
                    },
                ) => {
                    ensure!(passed > 0 || failed > 0, "Empty browser run");
                    if failed != 0 {
                        return Ok(Fail("e2e-failed"));
                    }
                    ensure!(
                        screenshot.as_ref() == Some(&screenshot_sha256)
                            || captures.as_ref().is_some_and(|c| {
                                c.frames
                                    .iter()
                                    .any(|f| f.result() && f.sha256 == screenshot_sha256)
                            }),
                        "Browser run lacks a resulting screenshot"
                    );
                }
                (
                    "success" | "failure",
                    Observation::Request {
                        method,
                        status,
                        response_sha256,
                    },
                ) => {
                    ensure!(
                        matches!(
                            method.as_str(),
                            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
                        ) && (100..600).contains(&status)
                            && hash(&response_sha256),
                        "Invalid response evidence"
                    );
                    let ok = if kind == "success" {
                        (200..300).contains(&status)
                    } else {
                        (400..600).contains(&status)
                    };
                    if !ok {
                        outcome = outcome.merge(EvidenceOutcome::Fail("api-status-mismatch"));
                    }
                }
                (
                    "output",
                    Observation::Cli {
                        exit_code,
                        stdout_sha256,
                        file_sha256,
                    },
                ) => {
                    ensure!(
                        hash(&stdout_sha256) && file_sha256.as_deref().is_none_or(hash),
                        "Invalid CLI evidence"
                    );
                    if exit_code != 0 {
                        outcome = outcome.merge(EvidenceOutcome::Fail("cli-exit-nonzero"));
                    }
                }
                (
                    "trace",
                    Observation::Trace {
                        transitions,
                        violations,
                    },
                ) => {
                    ensure!(transitions > 0, "Empty trace");
                    if violations != 0 {
                        outcome = outcome.merge(EvidenceOutcome::Fail("trace-violations"));
                    }
                }
                (
                    "frames",
                    Observation::Frames {
                        target_id,
                        target_pid,
                        target_window_id,
                        frames,
                    },
                ) => {
                    ensure!(
                        clean_id(&target_id)
                            && target_window_id.as_deref().is_none_or(clean_id)
                            && (2..=MAX_FRAMES).contains(&frames.len()),
                        "Invalid frame manifest"
                    );
                    let start = DateTime::<Utc>::from(self.started);
                    let finish = DateTime::<Utc>::from(end);
                    let (mut first, mut last) = (finish, start);
                    let mut phases = [None::<DateTime<Utc>>; 3];
                    let mut ids = BTreeSet::new();
                    for frame in &frames {
                        ensure!(
                            clean_id(&frame.frame_id)
                                && clean_id(&frame.step_id)
                                && frame.media_type == "image/png"
                                && hash(&frame.sha256)
                                && ids.insert(&frame.frame_id)
                                && files.remove(std::ffi::OsStr::new(&frame.file)),
                            "Invalid frame metadata"
                        );
                        let time = timestamp(&frame.capture_time)?;
                        ensure!((start..=finish).contains(&time), "Stale capture");
                        first = first.min(time);
                        last = last.max(time);
                        let phase = match frame.phase.as_str() {
                            "before" => 0,
                            "after" => 1,
                            "reopen" => 2,
                            "clip" => continue,
                            _ => bail!("Invalid frame phase"),
                        };
                        phases[phase] = Some(phases[phase].map_or(time, |old| old.min(time)));
                    }
                    let [Some(before), Some(after), reopen] = phases else {
                        bail!("Missing before or after frame");
                    };
                    ensure!(
                        before <= after && reopen.map_or(!self.require_reopen, |t| after <= t),
                        "Missing or out-of-order resulting frame"
                    );
                    let mut remaining = MAX_FRAME_BYTES;
                    for frame in &frames {
                        self.read_frame(frame, end, &mut remaining)?;
                    }
                    for frame in &frames {
                        refs.push(json!({
                            "kind": "frame",
                            "frame_id": frame.frame_id,
                            "step_id": frame.step_id,
                            "phase": frame.phase,
                            "target_id": target_id,
                            "capture_time": frame.capture_time,
                            "ref": format!("verify-{}/{}", self.invocation, frame.file),
                            "sha256": frame.sha256,
                        }));
                    }
                    captures = Some(Captures {
                        target_id,
                        target_pid,
                        target_window_id,
                        first,
                        last,
                        frames,
                    });
                }
                (
                    "focus",
                    Observation::Focus {
                        target_id,
                        platform,
                        tool,
                        tool_version,
                        delivery_mode,
                        target_pid,
                        target_window_id,
                        continuous_observer,
                        observer_reliable,
                        focus_stolen,
                        wrong_window,
                        focus_events_count,
                        started_at,
                        ended_at,
                    },
                ) => {
                    if !matches!(
                        delivery_mode.as_str(),
                        "headless-disposable" | "background-window"
                    ) {
                        return Ok(Fail("foreground-delivery-forbidden"));
                    }
                    if focus_stolen || wrong_window {
                        return Ok(Fail("focus-stolen-or-wrong-window"));
                    }
                    ensure!(
                        matches!(platform.as_str(), "macos" | "windows" | "linux")
                            && clean_id(&tool)
                            && clean_id(&tool_version),
                        "Invalid focus receipt metadata"
                    );
                    if !continuous_observer || !observer_reliable || focus_events_count == 0 {
                        return Ok(Blocked("unreliable-focus-observer"));
                    }
                    let Some(c) = &captures else {
                        return Ok(Blocked("missing-focus-captures"));
                    };
                    if target_id.as_ref() != Some(&c.target_id) {
                        return Ok(Blocked("unbound-focus-target"));
                    }
                    if desktop && delivery_mode != "background-window" {
                        return Ok(Blocked("unbound-background-target"));
                    }
                    if delivery_mode == "background-window"
                        && (!target_pid.is_some_and(|p| p > 0)
                            || target_pid != c.target_pid
                            || target_window_id.is_none()
                            || target_window_id != c.target_window_id)
                    {
                        return Ok(Blocked("unbound-background-target"));
                    }
                    let from = timestamp(&started_at)?;
                    let to = timestamp(&ended_at)?;
                    if from < DateTime::<Utc>::from(self.started)
                        || from > c.first
                        || to < c.last
                        || to > DateTime::<Utc>::from(end)
                    {
                        return Ok(Blocked("unbound-focus-interval"));
                    }
                }
                (
                    "visual",
                    Observation::Visual {
                        model,
                        model_version,
                        rubric_version,
                        network_isolated,
                        tools_disabled,
                        redacted_inputs_only,
                        criteria,
                    },
                ) => {
                    ensure!(
                        clean_id(&model)
                            && clean_id(&model_version)
                            && clean_id(&rubric_version)
                            && !criteria.is_empty(),
                        "Invalid visual assessment metadata"
                    );
                    if !network_isolated || !tools_disabled || !redacted_inputs_only {
                        outcome = Blocked("visual-isolation-missing");
                    }
                    let Some(captures) = &captures else {
                        return Ok(Blocked("missing-visual-captures"));
                    };
                    let mut ids = BTreeSet::new();
                    let mut saw_reopen = false;
                    for criterion in &criteria {
                        let Criterion::Record(c) = criterion else {
                            outcome = outcome.merge(Blocked("invalid-artifacts"));
                            continue;
                        };
                        if !clean_id(&c.criterion_id) || !clean_text(&c.observation) {
                            outcome = outcome.merge(Blocked("invalid-artifacts"));
                            continue;
                        }
                        if !ids.insert(&c.criterion_id) {
                            outcome = outcome.merge(Blocked("duplicate-visual-criterion"));
                        }
                        let mut result = false;
                        let mut reopen = false;
                        let bound = c.frame_refs.iter().all(|id| {
                            let Some(frame) = captures.frames.iter().find(|f| &f.frame_id == id)
                            else {
                                return false;
                            };
                            result |= frame.result();
                            reopen |= frame.phase == "reopen";
                            true
                        });
                        if !bound || c.frame_refs.is_empty() {
                            outcome = outcome.merge(Blocked("unknown-visual-frame-ref"));
                            continue;
                        }
                        if !result {
                            outcome = outcome.merge(Blocked("missing-visual-result"));
                            continue;
                        }
                        saw_reopen |= reopen;
                        outcome = outcome.merge(match c.verdict.as_str() {
                            "pass" => Pass,
                            "fail" => Fail("visual-rubric-defect"),
                            "inconclusive" => Blocked("visual-inconclusive"),
                            _ => Blocked("invalid-artifacts"),
                        });
                    }
                    if self.require_reopen && !saw_reopen {
                        outcome = outcome.merge(Blocked("missing-visual-reopen"));
                    }
                    refs.push(json!({
                        "kind": "visual-summary",
                        "meta": {
                            "model": model,
                            "model_version": model_version,
                            "rubric_version": rubric_version,
                        },
                        "criteria_count": criteria.len(),
                    }));
                }
                _ => bail!("Unexpected artifact type"),
            }
            Ok(outcome)
        };

        let (mut mechanical, mut visual, mut focus) = (Pass, Pass, Pass);
        // Bind frames first, but don't let any unreadable receipt erase another observation.
        let mut observe = |kind: &str| inspect(kind).unwrap_or(Blocked("invalid-artifacts"));
        let manifest = required.iter().any(|k| k == "frames");
        if manifest {
            visual = observe("frames");
        } else if required.iter().any(|k| k == "screenshot") {
            mechanical = observe("screenshot");
        }
        for kind in required {
            let axis = match kind.as_str() {
                "frames" | "screenshot" => continue,
                "visual" => &mut visual,
                "focus" => &mut focus,
                _ => &mut mechanical,
            };
            *axis = axis.merge(observe(kind));
        }
        if !files.is_empty() {
            // Orphaned images from a broken manifest aren't desktop state assertions.
            let axis = if manifest {
                &mut visual
            } else {
                &mut mechanical
            };
            *axis = axis.merge(Blocked("invalid-artifacts"));
        }
        Ok((refs, mechanical, visual, focus))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;
    use EvidenceOutcome::{Blocked, Fail, Pass};

    /// Minimal valid 1x1 PNG (signature + IHDR + non-empty IDAT + IEND).
    fn sample_png(payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        // IHDR: 1x1, 8-bit grayscale
        let mut ihdr = [0u8; 13];
        ihdr[3] = 1;
        ihdr[7] = 1;
        ihdr[8] = 8;
        out.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&ihdr);
        out.extend_from_slice(&[0u8; 4]);
        // IDAT
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(b"IDAT");
        out.extend_from_slice(payload);
        out.extend_from_slice(&[0u8; 4]);
        // IEND
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(b"IEND");
        out.extend_from_slice(&[0u8; 4]);
        out
    }

    fn time(run: &Run<'_>, millis: u64) -> String {
        DateTime::<Utc>::from(run.started + Duration::from_millis(millis)).to_rfc3339()
    }

    fn setup_ui_run(host: &Path) -> Run<'static> {
        let mut cmd = Command::new("echo");
        // macOS temporary paths can start with /var, a symlink rejected by open_regular.
        let host = host.canonicalize().unwrap();
        let run = Run::begin(&mut cmd, &host, "abc:1234", "ui-save", true).unwrap();
        let before = sample_png(b"before-frame");
        let after = sample_png(b"after-frame");
        let reopen = sample_png(b"reopen-frame");
        let after_sha = digest(&after);
        fs::write(run.directory.join("before.png"), &before).unwrap();
        fs::write(run.directory.join("after.png"), &after).unwrap();
        fs::write(run.directory.join("reopen.png"), &reopen).unwrap();

        fs::write(
            run.directory.join("frames.json"),
            serde_json::to_vec(&json!({
                "invocation": run.invocation,
                "revision": run.revision,
                "check": "ui-save",
                "target_id": "flashwright:ctx-1",
                "frames": [
                    {"frame_id":"f-before","step_id":"open","phase":"before","file":"before.png","media_type":"image/png","sha256":digest(&before),"capture_time":time(&run, 2)},
                    {"frame_id":"f-after","step_id":"save","phase":"after","file":"after.png","media_type":"image/png","sha256":after_sha,"capture_time":time(&run, 3)},
                    {"frame_id":"f-reopen","step_id":"reopen","phase":"reopen","file":"reopen.png","media_type":"image/png","sha256":digest(&reopen),"capture_time":time(&run, 4)}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            run.directory.join("focus.json"),
            serde_json::to_vec(&json!({
                "invocation": run.invocation,
                "revision": run.revision,
                "check": "ui-save",
                "target_id": "flashwright:ctx-1",
                "platform": "windows",
                "tool": "flashwright",
                "tool_version": "0.1.0",
                "delivery_mode": "headless-disposable",
                "target_pid": 4321,
                "target_window_id": "headless-1",
                "continuous_observer": true,
                "observer_reliable": true,
                "focus_stolen": false,
                "wrong_window": false,
                "focus_events_count": 12,
                "started_at": time(&run, 1),
                "ended_at": time(&run, 5)
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            run.directory.join("console.json"),
            serde_json::to_vec(&json!({
                "invocation": run.invocation,
                "revision": run.revision,
                "check": "ui-save",
                "errors": 0
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            run.directory.join("e2e.json"),
            serde_json::to_vec(&json!({
                "invocation": run.invocation,
                "revision": run.revision,
                "check": "ui-save",
                "passed": 2,
                "failed": 0,
                "screenshot_sha256": after_sha
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            run.directory.join("visual.json"),
            serde_json::to_vec(&json!({
                "invocation": run.invocation,
                "revision": run.revision,
                "check": "ui-save",
                "model": "gemma4:12b",
                "model_version": "sha256:abc",
                "rubric_version": "1",
                "network_isolated": true,
                "tools_disabled": true,
                "redacted_inputs_only": true,
                "criteria": [{
                    "criterion_id": "C1-saved-value",
                    "frame_refs": ["f-reopen"],
                    "observation": "Observed saved value",
                    "verdict": "pass"
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        run
    }

    fn change(run: &Run<'_>, kind: &str, edit: impl FnOnce(&mut Value)) {
        let path = run.directory.join(format!("{kind}.json"));
        let mut receipt = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        edit(&mut receipt);
        fs::write(path, serde_json::to_vec(&receipt).unwrap()).unwrap();
    }

    fn axes(run: &Run<'_>, desktop: bool) -> [EvidenceOutcome; 3] {
        let req = ["visual", "console", "e2e", "focus", "frames"].map(String::from);
        let end = SystemTime::now() + Duration::from_secs(1);
        let (_, mechanical, visual, focus) = run.collect(&req, end, desktop).unwrap();
        [mechanical, visual, focus]
    }

    #[test]
    fn birdman_pilot_conditions_pass_fail_and_blocked_semantics() {
        let host = tempdir().unwrap();
        let mut run = setup_ui_run(host.path());
        run.require_reopen();
        assert_eq!(axes(&run, false), [Pass; 3]);
        change(&run, "e2e", |r| r["failed"] = json!(1));
        assert_eq!(axes(&run, false), [Fail("e2e-failed"), Pass, Pass]);

        let run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            r["criteria"][0]["frame_refs"] = json!(["f-after"]);
            r["criteria"][0]["verdict"] = json!("fail");
        });
        assert_eq!(
            axes(&run, false),
            [Pass, Fail("visual-rubric-defect"), Pass]
        );

        let run = setup_ui_run(host.path());
        change(&run, "focus", |r| r["focus_stolen"] = json!(true));
        assert_eq!(
            axes(&run, false),
            [Pass, Pass, Fail("focus-stolen-or-wrong-window")]
        );

        let run = setup_ui_run(host.path());
        change(&run, "frames", |r| r["invocation"] = json!("other-run-id"));
        assert!(matches!(
            axes(&run, false),
            [Blocked(_), Blocked(_), Blocked(_)]
        ));

        let run = setup_ui_run(host.path());
        change(&run, "focus", |r| {
            r["observer_reliable"] = json!(false);
            r["focus_events_count"] = json!(0);
        });
        assert_eq!(
            axes(&run, false),
            [Pass, Pass, Blocked("unreliable-focus-observer")]
        );

        let run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            r["criteria"][0]["frame_refs"] = json!(["f-hallucinated"])
        });
        assert_eq!(
            axes(&run, false),
            [Pass, Blocked("unknown-visual-frame-ref"), Pass]
        );

        let run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            r["criteria"][0]["verdict"] = json!("inconclusive")
        });
        assert_eq!(
            axes(&run, false),
            [Pass, Blocked("visual-inconclusive"), Pass]
        );
    }

    #[test]
    fn missing_or_malformed_receipts_never_hide_independent_failures() {
        let host = tempdir().unwrap();
        let run = setup_ui_run(host.path());
        change(&run, "focus", |r| r["wrong_window"] = json!(true));
        change(&run, "e2e", |r| r["failed"] = json!(1));
        fs::remove_file(run.directory.join("visual.json")).unwrap();
        let failures = [
            Fail("e2e-failed"),
            Blocked("invalid-artifacts"),
            Fail("focus-stolen-or-wrong-window"),
        ];
        assert_eq!(axes(&run, false), failures);
        fs::write(run.directory.join("visual.json"), b"{").unwrap();
        assert_eq!(axes(&run, false), failures);
        fs::write(run.directory.join("frames.json"), b"[]").unwrap();
        assert_eq!(axes(&run, false), failures);

        let run = setup_ui_run(host.path());
        fs::remove_file(run.directory.join("console.json")).unwrap();
        fs::remove_file(run.directory.join("e2e.json")).unwrap();
        fs::write(run.directory.join("frames.json"), b"{").unwrap();
        change(&run, "focus", |r| r["focus_stolen"] = json!(true));
        let req = ["frames", "focus", "visual"].map(String::from);
        let end = SystemTime::now() + Duration::from_secs(1);
        let (_, mechanical, visual, focus) = run.collect(&req, end, true).unwrap();
        assert_eq!(mechanical, Pass);
        assert_eq!(visual, Blocked("invalid-artifacts"));
        assert_eq!(focus, Fail("focus-stolen-or-wrong-window"));

        let run = setup_ui_run(host.path());
        change(&run, "console", |r| r["errors"] = json!(1));
        fs::remove_file(run.directory.join("e2e.json")).unwrap();
        fs::remove_file(run.directory.join("focus.json")).unwrap();
        change(&run, "visual", |r| {
            r["criteria"][0]["verdict"] = json!("fail");
            let criteria = r["criteria"].as_array_mut().unwrap();
            criteria.insert(0, json!({}));
            criteria.push(json!(null));
        });
        assert_eq!(
            axes(&run, false),
            [
                Fail("console-errors"),
                Fail("visual-rubric-defect"),
                Blocked("invalid-artifacts")
            ]
        );
    }

    #[test]
    fn require_result_phases_and_distinct_assessment_bindings() {
        let host = tempdir().unwrap();
        let run = setup_ui_run(host.path());
        change(&run, "e2e", |r| {
            r["screenshot_sha256"] = json!(digest(&sample_png(b"before-frame")));
        });
        change(&run, "visual", |r| {
            r["criteria"][0]["frame_refs"] = json!(["f-before"])
        });
        assert_eq!(
            axes(&run, false),
            [
                Blocked("invalid-artifacts"),
                Blocked("missing-visual-result"),
                Pass
            ]
        );
        change(&run, "frames", |r| {
            r["frames"].as_array_mut().unwrap().truncate(1)
        });
        for name in ["after.png", "reopen.png"] {
            fs::remove_file(run.directory.join(name)).unwrap();
        }
        assert!(matches!(
            axes(&run, false),
            [Blocked(_), Blocked(_), Blocked(_)]
        ));

        let mut run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            r["criteria"][0]["frame_refs"] = json!(["f-after"])
        });
        run.require_reopen();
        assert_eq!(
            axes(&run, false),
            [Pass, Blocked("missing-visual-reopen"), Pass]
        );

        let mut run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            r["criteria"][0]["frame_refs"] = json!(["f-after"])
        });
        change(&run, "frames", |r| {
            r["frames"].as_array_mut().unwrap().truncate(2)
        });
        fs::remove_file(run.directory.join("reopen.png")).unwrap();
        assert_eq!(axes(&run, false), [Pass; 3]);
        run.require_reopen();
        assert!(matches!(axes(&run, false)[1], Blocked(_)));

        let run = setup_ui_run(host.path());
        change(&run, "visual", |r| {
            let duplicate = r["criteria"][0].clone();
            r["criteria"].as_array_mut().unwrap().push(duplicate);
        });
        assert_eq!(axes(&run, false)[1], Blocked("duplicate-visual-criterion"));
    }

    #[test]
    fn focus_requires_continuous_matching_target_and_actual_run_clock() {
        let host = tempdir().unwrap();
        let run = setup_ui_run(host.path());
        assert_eq!(axes(&run, true)[2], Blocked("unbound-background-target"));
        change(&run, "focus", |r| {
            r["delivery_mode"] = json!("background-window");
            r["tool"] = json!("cua-driver");
            r["target_id"] = json!("native:test");
            r["target_window_id"] = json!("window-1");
        });
        change(&run, "frames", |r| {
            r["target_id"] = json!("native:test");
            r["target_pid"] = json!(4321);
            r["target_window_id"] = json!("window-1");
        });
        assert_eq!(axes(&run, true), [Pass; 3]);
        for (field, value) in [
            ("target_pid", json!(4322)),
            ("target_window_id", json!("window-2")),
            ("target_id", json!("another")),
            ("target_id", Value::Null),
            ("started_at", json!(time(&run, 3))),
            ("ended_at", json!(time(&run, 3))),
            ("ended_at", json!(time(&run, 0))),
            ("started_at", json!("2001-01-01T00:00:00Z")),
            ("ended_at", json!("9999-01-01T00:00:00Z")),
            ("ended_at", json!("not-a-time")),
        ] {
            let mut old = Value::Null;
            change(&run, "focus", |r| {
                old = std::mem::replace(&mut r[field], value)
            });
            assert!(
                matches!(axes(&run, true), [Pass, Pass, Blocked(_)]),
                "{field}"
            );
            change(&run, "focus", |r| r[field] = old);
        }
        change(&run, "focus", |r| r["delivery_mode"] = json!("foreground"));
        assert_eq!(axes(&run, true)[2], Fail("foreground-delivery-forbidden"));

        let run = setup_ui_run(host.path());
        change(&run, "focus", |r| r["target_id"] = json!("other-context"));
        assert_eq!(axes(&run, false)[2], Blocked("unbound-focus-target"));
        change(&run, "frames", |r| {
            r["frames"][1]["capture_time"] = json!(time(&run, 1))
        });
        assert!(matches!(axes(&run, false)[1], Blocked(_)));
        change(&run, "frames", |r| {
            r["frames"][0]["capture_time"] = json!("2001-01-01T00:00:00Z")
        });
        assert!(matches!(axes(&run, false)[1], Blocked(_)));
    }

    #[test]
    fn reject_frame_aliases_and_bound_image_work_and_report_expansion() {
        let host = tempdir().unwrap();
        let run = setup_ui_run(host.path());
        change(&run, "frames", |r| {
            r["frames"][1]["file"] = json!("before.png");
            r["frames"][1]["sha256"] = json!(digest(&sample_png(b"before-frame")));
        });
        fs::remove_file(run.directory.join("after.png")).unwrap();
        assert!(matches!(axes(&run, false)[1], Blocked(_)));

        let run = setup_ui_run(host.path());
        change(&run, "frames", |r| r["target_id"] = json!("a".repeat(129)));
        assert!(matches!(axes(&run, false)[1], Blocked(_)));

        let run = setup_ui_run(host.path());
        let bytes = sample_png(b"after-frame");
        change(&run, "frames", |r| {
            let frames = r["frames"].as_array_mut().unwrap();
            while frames.len() <= MAX_FRAMES {
                let mut extra = frames[1].clone();
                let file = format!("extra-{}.png", frames.len());
                fs::write(run.directory.join(&file), &bytes).unwrap();
                extra["file"] = json!(file);
                extra["frame_id"] = json!(file);
                frames.push(extra);
            }
        });
        assert!(matches!(axes(&run, false)[1], Blocked(_)));

        let run = setup_ui_run(host.path());
        let mut remaining = (bytes.len() + sample_png(b"before-frame").len() - 1) as u64;
        let end = SystemTime::now() + Duration::from_secs(1);
        let manifest = fs::read(run.directory.join("frames.json")).unwrap();
        let receipt: Receipt = serde_json::from_slice(&manifest).unwrap();
        let Observation::Frames { frames, .. } = receipt.result else {
            panic!("Expected a frame manifest");
        };
        run.read_frame(&frames[0], end, &mut remaining).unwrap();
        assert!(run.read_frame(&frames[1], end, &mut remaining).is_err());
    }
}
