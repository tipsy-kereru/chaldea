//! Export persisted events in the strict `chaldea-trace --runtime-single` format.
use crate::models::StatePathSecurityError;
use crate::store::StateStore;
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::{json, ser::PrettyFormatter, Serializer, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn export_runtime_trace(
    store: &StateStore,
    run_id: &str,
    description: Option<&str>,
) -> Result<Value> {
    let run = store.get_run(run_id)?;
    let tasks: Vec<_> = store
        .list_tasks(run_id)?
        .into_iter()
        .map(|t| t.task_id)
        .collect();
    let mut events = store.read_raw_trace_events(run_id)?;
    let mut revisions = HashMap::new();
    for event in &mut events {
        for pointer in ["/rev", "/resultRev", "/approval/rev"] {
            let Some(rev) = event.pointer_mut(pointer) else {
                continue;
            };
            if rev.is_null() || rev.is_i64() || rev.is_u64() {
                continue;
            }
            let key = match rev.take() {
                Value::String(s) => s,
                other => other.to_string(),
            };
            let next = revisions.len() + 1;
            *rev = Value::from(*revisions.entry(key).or_insert(next));
        }
    }
    let description = description
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Exported Chaldea runtime trace for run {run_id}"));
    let mut trace = json!({"description":description,"tasks":tasks,"budget":run.budget_max_turns});
    trace["events"] = Value::Array(events);
    Ok(trace)
}

#[cfg(windows)]
fn single_link(path: &Path) -> Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let file = fs::File::open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns the handle for the duration of the query.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(info.nNumberOfLinks == 1)
}

fn check_destination(store: &StateStore, path: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    ensure!(
        !path.components().any(|part| matches!(part, std::path::Component::Normal(name)
            if name.to_string_lossy().contains(':') || name.to_string_lossy().ends_with([' ', '.']))),
        StatePathSecurityError(format!("Ambiguous trace destination: {}", path.display()))
    );
    let path = store.trace_destination(path)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            #[cfg(unix)]
            let single = std::os::unix::fs::MetadataExt::nlink(&meta) == 1;
            #[cfg(windows)]
            let single = meta.is_file() && single_link(&path)?;
            ensure!(
                meta.is_file() && single,
                StatePathSecurityError(format!("Unsafe trace destination: {}", path.display()))
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(path)
}

pub fn write_runtime_trace(
    store: &StateStore,
    run_id: &str,
    output_path: &Path,
    description: Option<&str>,
) -> Result<PathBuf> {
    let path = check_destination(store, output_path)?;
    let data = export_runtime_trace(store, run_id, description)?;
    let parent = path.parent().context("Missing trace directory")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut file = BufWriter::new(&mut tmp);
        data.serialize(&mut Serializer::with_formatter(
            &mut file,
            PrettyFormatter::with_indent(b" "),
        ))?;
        file.write_all(b"\n")?;
        file.flush()?;
    }
    tmp.as_file().sync_all()?;
    ensure!(
        check_destination(store, output_path)? == path,
        StatePathSecurityError("Trace destination changed during export".into())
    );
    tmp.persist(&path)?;
    Ok(output_path.to_owned())
}

pub fn replay_with_lean_checker(trace_path: &Path, checker_binary: &Path) -> Result<Output> {
    Ok(Command::new(checker_binary)
        .arg("--runtime-single")
        .arg(trace_path)
        .output()?)
}
