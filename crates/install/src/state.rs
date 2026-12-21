use crate::fsops::{backup_file, inspect, move_state, same_path, set_directory_metadata};
use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(PartialEq)]
struct Entry {
    permissions: Permissions,
    modified: SystemTime,
    bytes: Option<Vec<u8>>,
}

type Snapshot = BTreeMap<PathBuf, Entry>;

fn snapshot(root: &Path) -> Result<Snapshot> {
    let mut result = Snapshot::new();
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let info =
            inspect(&path)?.with_context(|| format!("State disappeared: {}", path.display()))?;
        ensure!(
            info.is_dir() || info.is_file(),
            "Unsupported state file type: {}",
            path.display()
        );
        let bytes = if info.is_dir() {
            for child in fs::read_dir(&path)? {
                pending.push(child?.path());
            }
            None
        } else {
            Some(fs::read(&path)?)
        };
        result.insert(
            path.strip_prefix(root)?.to_owned(),
            Entry {
                permissions: info.permissions(),
                modified: info.modified()?,
                bytes,
            },
        );
    }
    Ok(result)
}

#[derive(PartialEq)]
pub struct Migration {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub backup: PathBuf,
    original: Snapshot,
}

impl Migration {
    pub fn plan(project: &Path, skills: Option<&Path>) -> Result<Option<Self>> {
        let mut source = None;
        for name in [".caldea", ".calidea"] {
            let path = project.join(name);
            if inspect(&path)?.is_some() {
                ensure!(
                    source.is_none(),
                    "Conflicting project state roots; manual reconciliation is required."
                );
                source = Some(path);
            }
        }
        let Some(source) = source else {
            return Ok(None);
        };
        let destination = project.join(".chaldea");
        ensure!(
            inspect(&destination)?.is_none(),
            "Conflicting project state roots; manual reconciliation is required."
        );
        let original = snapshot(&source)?;
        let base = format!("{}-backup", source.file_name().unwrap().to_string_lossy());
        let mut backup = project.join(&base);
        let mut index = 0;
        while inspect(&backup)?.is_some() {
            index += 1;
            backup = project.join(format!("{base}.{index}"));
        }
        if let Some(root) = skills {
            for path in [&source, &destination, &backup] {
                ensure!(
                    !root.ancestors().any(|parent| same_path(path, parent)),
                    "Skill root overlaps project state migration: {}",
                    root.display()
                );
            }
        }
        Ok(Some(Self {
            source,
            destination,
            backup,
            original,
        }))
    }

    fn copy_backup(&self) -> Result<()> {
        // Use captured bytes, not a second recursive copy that could follow a new redirect.
        let target = |name: &Path| {
            if name.as_os_str().is_empty() {
                self.backup.clone()
            } else {
                self.backup.join(name)
            }
        };
        for (name, entry) in &self.original {
            let path = target(name);
            if let Some(data) = &entry.bytes {
                backup_file(&path, data, &entry.permissions, entry.modified)?;
            } else {
                inspect(&path)?;
                fs::create_dir(&path)?;
            }
        }
        // Creating children changes directory mtimes, and a directory may be read-only.
        for (name, entry) in self.original.iter().rev() {
            if entry.bytes.is_none() {
                set_directory_metadata(&target(name), &entry.permissions, entry.modified)?;
            }
        }
        Ok(())
    }

    pub fn apply(&self) -> Result<()> {
        ensure!(
            snapshot(&self.source)? == self.original && inspect(&self.destination)?.is_none(),
            "State changed after preflight: {}",
            self.source.display()
        );
        ensure!(
            inspect(&self.backup)?.is_none(),
            "State backup destination became occupied: {}",
            self.backup.display()
        );
        self.copy_backup()?;
        #[cfg(test)]
        crate::tests::inject(crate::tests::Event::Backup(&self.source, &self.backup))?;
        let copied = snapshot(&self.backup)?;
        ensure!(
            snapshot(&self.source)? == self.original,
            "State changed while backing up: {}",
            self.source.display()
        );
        // Copied metadata can be quantized. The source comparison above remains strict.
        ensure!(
            self.original
                .iter()
                .map(|(name, e)| (name, &e.bytes))
                .eq(copied.iter().map(|(name, e)| (name, &e.bytes))),
            "State backup structure or bytes differ: {}",
            self.backup.display()
        );
        move_state(&self.source, &self.destination)
    }

    pub fn rollback(&self) -> Result<()> {
        ensure!(
            inspect(&self.source)?.is_none() && snapshot(&self.destination)? == self.original,
            "Concurrent state change; original backup retained."
        );
        move_state(&self.destination, &self.source)
    }
}
