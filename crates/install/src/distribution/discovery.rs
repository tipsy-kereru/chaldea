//! One user-owned locator, never an executable search path or a project setting.
use super::{directory, verify, PinnedDir, VERSION};
use crate::fsops::{absolute, contains_directory, same_directory};
use anyhow::{ensure, Context, Result};
use chaldea_settings::handoff;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Locator {
    chaldea_home_v1: PathBuf,
}

fn profile() -> Result<PathBuf> {
    // Unit tests share a process. Never change its environment or read the operator's profile.
    #[cfg(test)]
    let dir = {
        thread_local! {
            static PROFILE: tempfile::TempDir = tempfile::tempdir().unwrap();
        }
        PROFILE.with(|dir| dir.path().canonicalize())?
    };
    #[cfg(all(not(test), windows))]
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Specify --home")?);
    #[cfg(all(not(test), not(windows)))]
    let dir = crate::fsops::home()?;
    ensure!(dir.is_absolute(), "Invalid user profile; specify --home");
    absolute(&dir)
}

pub(crate) fn default_home() -> Result<PathBuf> {
    Ok(profile()?.join(if cfg!(windows) {
        "Chaldea"
    } else {
        ".local/share/chaldea"
    }))
}

fn location() -> Result<PathBuf> {
    Ok(profile()?.join(if cfg!(windows) {
        "chaldea-home.json"
    } else {
        ".chaldea-home.json"
    }))
}

pub(crate) fn lookup() -> Result<Option<PathBuf>> {
    let path = location()?;
    let Some(bytes) = handoff::read_private_receipt(&path)
        .with_context(|| format!("Unsafe Chaldea home registration: {path:?}"))?
    else {
        return Ok(None);
    };
    ensure!(directory(path.parent().unwrap())?, "Missing user profile");
    ensure!(
        bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "Expected a Chaldea home registration object"
    );
    let home = serde_json::from_slice::<Locator>(&bytes)
        .with_context(|| format!("Invalid Chaldea home registration: {path:?}"))?
        .chaldea_home_v1;
    ensure!(
        home.is_absolute() && absolute(&home)? == home,
        "Invalid registered Chaldea home: {home:?}"
    );
    Ok(Some(home))
}

pub(crate) fn outside(project: &Path) -> Result<()> {
    ensure!(
        !contains_directory(project, &profile()?)?,
        "Keep the user registration outside the project and package source"
    );
    Ok(())
}

pub(crate) struct Registration {
    pub path: PathBuf,
    parent: PinnedDir,
    bytes: Vec<u8>,
}

impl Registration {
    pub fn plan(home: &Path, source: &Path, isolated: bool) -> Result<Option<Self>> {
        let path = location()?;
        let parent = path.parent().unwrap();
        // The leaf may not exist yet. Compare its parent by identity and reserve
        // the name even for isolated publications and case-insensitive volumes.
        for part in home.ancestors() {
            if part
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case(path.file_name().unwrap()))
            {
                ensure!(
                    !same_directory(part.parent().unwrap(), parent)?,
                    "The home registration path is reserved: {path:?}"
                );
            }
        }
        if isolated {
            return Ok(None);
        }
        outside(source)?;
        if let Some(existing) = lookup()? {
            ensure!(
                same_directory(&existing, home)?,
                "Preserving registered home {existing:?}; use --home with --no-register for an isolated installation"
            );
            return Ok(None);
        }
        ensure!(
            directory(parent)? && !contains_directory(home, parent)?,
            "Keep the Chaldea home separate from its user registration"
        );
        let bytes = serde_json::to_vec(&Locator {
            chaldea_home_v1: home.to_owned(),
        })?;
        ensure!(bytes.len() <= 64 * 1024, "Home registration too large");
        Ok(Some(Self {
            parent: PinnedDir::pin(parent)?,
            path,
            bytes,
        }))
    }

    pub fn publish(self, home: &Path) -> Result<()> {
        verify(home, VERSION)?;
        self.parent.check()?;
        handoff::create_private_receipt(&self.path, &self.bytes)
    }
}
