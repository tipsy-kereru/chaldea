use crate::verification::digest;
use anyhow::{bail, ensure, Result};
use chaldea_settings::handoff::open_regular;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};
use uuid::Uuid;

pub(super) struct Run<'a> {
    pub invocation: String,
    pub started: SystemTime,
    fresh_since: SystemTime,
    revision: &'a str,
    check: &'a str,
    directory: PathBuf,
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
}

fn hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

// Check the PNG framing; the approved browser driver attests the rendered bytes.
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
            directory,
        })
    }

    pub fn collect(&self, required: &[String], end: SystemTime) -> Result<(Vec<Value>, bool)> {
        let mut refs = Vec::with_capacity(required.len());
        let mut passed = true;
        let mut screenshot = None;
        let mut attested = None;
        for kind in required {
            let image = kind == "screenshot";
            let name = if image {
                "screenshot.png".into()
            } else {
                format!("{kind}.json")
            };
            let file = open_regular(&self.directory.join(&name))?;
            let meta = file.metadata()?;
            let limit = if image { 16 * 1024 * 1024 } else { 4096 };
            ensure!(
                meta.len() <= limit && (self.fresh_since..=end).contains(&meta.modified()?),
                "Stale or oversized evidence"
            );
            let mut bytes = Vec::with_capacity(meta.len() as usize);
            file.take(limit + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 == meta.len(), "Evidence changed");
            let sha256 = digest(&bytes);
            refs.push(json!({"kind":kind, "ref":format!("verify-{}/{name}", self.invocation), "sha256":sha256}));
            if image {
                ensure!(png(&bytes), "Invalid screenshot");
                screenshot = Some(sha256);
                continue;
            }
            let receipt: Receipt = serde_json::from_slice(&bytes)?;
            ensure!(
                receipt.invocation == self.invocation
                    && receipt.revision == self.revision
                    && receipt.check == self.check,
                "Unbound evidence"
            );
            passed &= match (kind.as_str(), receipt.result) {
                ("console", Observation::Console { errors }) => errors == 0,
                (
                    "e2e",
                    Observation::Browser {
                        passed,
                        failed,
                        screenshot_sha256,
                    },
                ) => {
                    ensure!(passed > 0 || failed > 0, "Empty browser run");
                    attested = Some(screenshot_sha256);
                    failed == 0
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
                    if kind == "success" {
                        (200..300).contains(&status)
                    } else {
                        (400..600).contains(&status)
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
                    exit_code == 0
                }
                (
                    "trace",
                    Observation::Trace {
                        transitions,
                        violations,
                    },
                ) => {
                    ensure!(transitions > 0, "Empty trace");
                    violations == 0
                }
                _ => bail!("Unexpected artifact type"),
            };
        }
        ensure!(
            screenshot == attested,
            "Screenshot not bound to browser run"
        );
        ensure!(
            fs::read_dir(&self.directory)?.count() == refs.len(),
            "Unexpected artifacts"
        );
        Ok((refs, passed))
    }
}
