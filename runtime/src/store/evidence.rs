//! Only the supervisor can commit observations. Public deliveries cannot create receipts.
use super::*;
use crate::{
    criteria::{Change, Inventory},
    disk_gate::DodResult,
    verification::{digest, Contract, Counts},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn hash(value: impl Serialize) -> Result<String> {
    Ok(digest(&serde_json::to_vec(&value)?))
}

pub(super) fn pin(conn: &Connection, run: &RunRecord, spec: &TaskSpec, c: &Contract) -> Result<()> {
    let root = Path::new(&run.worktree_path);
    let baseline = if root.join(".git").try_exists()? {
        let inventory = Inventory::collect(root, c)?;
        inventory.require_coverage(c)?;
        Some(serde_json::to_string(&inventory)?)
    } else {
        None
    };
    let contract = serde_json::to_string(c)?;
    let binding = hash((
        &run.run_id,
        spec.task_id,
        &run.base_rev,
        &spec.allowed_paths,
        &contract,
        &baseline,
    ))?;
    conn.execute("INSERT INTO verification_contracts(run_id,task_id,contract,baseline,binding) VALUES(?,?,?,?,?)",
        (&run.run_id,spec.task_id,contract,baseline,binding))?;
    Ok(())
}

fn pinned(
    conn: &Connection,
    run: &RunRecord,
    t: &TaskRecord,
) -> Result<(Contract, String, String)> {
    let (raw, baseline, binding): (String, String, String) = conn.query_row(
        "SELECT contract,baseline,binding FROM verification_contracts WHERE run_id=? AND task_id=?",
        (&run.run_id, t.task_id),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(
        binding
            == hash((
                &run.run_id,
                t.task_id,
                &run.base_rev,
                &t.allowed_paths,
                &raw,
                &baseline
            ))?,
        "Changed approval binding"
    );
    let c: Contract = serde_json::from_str(&raw)?;
    c.validate()?;
    ensure!(
        c.checks.iter().map(|c| &c.argv).eq(&t.dod_commands),
        "Changed verification commands"
    );
    Ok((c, baseline, binding))
}

fn worker(conn: &Connection, t: &TaskRecord) -> Result<i64> {
    let (attempt, ok): (i64,bool) = conn.query_row("SELECT attempt_id,status='exited' AND outcome='succeeded' FROM attempts WHERE run_id=? AND task_id=? AND role='worker' ORDER BY attempt_id DESC LIMIT 1",
        (&t.run_id,t.task_id),|r| Ok((r.get(0)?,r.get(1)?)))?;
    ensure!(ok, "Missing successful worker receipt");
    Ok(attempt)
}

pub(crate) struct Admission {
    pub contract: Contract,
    pub change: Change,
    attempt: i64,
    binding: String,
    revision: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultRow {
    id: String,
    kind: crate::verification::CheckKind,
    command: String,
    exit: i64,
    stdout: String,
    stderr: String,
    counts: Counts,
}

impl StateStore {
    pub(crate) fn verification_admission(
        &self,
        run: &RunRecord,
        t: &TaskRecord,
        rev: &str,
    ) -> Result<Admission> {
        let conn = self.connect()?;
        let (contract, baseline, binding) = pinned(&conn, run, t)?;
        let attempt = worker(&conn, t)?;
        ensure!(
            t.reported_rev.as_deref() == Some(rev)
                && t.pre_block_status.as_deref() == Some("verification"),
            "Not pending verification"
        );
        let baseline: Inventory = serde_json::from_str(&baseline)?;
        let current = Inventory::collect(Path::new(&run.worktree_path), &contract)?;
        let change = baseline.compare(&current, &contract, rev);
        Ok(Admission {
            contract,
            change,
            attempt,
            binding,
            revision: rev.into(),
        })
    }

    pub(crate) fn commit_checks(
        &self,
        t: &TaskRecord,
        epoch: i64,
        admission: Admission,
        dod: DodResult,
        next: Option<(Option<i64>, ActionKind, Option<Value>)>,
    ) -> Result<Option<OutboxRecord>> {
        let rev = &admission.revision;
        ensure!(
            matches!(admission.change, Change::Clean | Change::Replacement)
                && dod.passed
                && dod.failure_sig.is_none()
                && dod.results.len() == admission.contract.checks.len(),
            "Incomplete verification"
        );
        let replaced = admission.change == Change::Replacement;
        let mut rows = Vec::with_capacity(dod.results.len());
        for (check, result) in admission.contract.checks.iter().zip(dod.results) {
            ensure!(
                check.argv == result.command && result.exit_code == 0,
                "Unmatched command"
            );
            rows.push(ResultRow {
                id: check.id.clone(),
                kind: check.kind,
                command: hash(&check.argv)?,
                exit: result.exit_code,
                stdout: digest(result.stdout.as_bytes()),
                stderr: digest(result.stderr.as_bytes()),
                counts: result.counts.context("Missing execution counts")?,
            });
        }
        let results = serde_json::to_string(&rows)?;
        let id = &t.run_id;
        let tid = t.task_id;
        let (did, scheduled) = self.mutate(id, Some(epoch), |conn, run| {
            let current = task(conn,id,tid)?;
            ensure!(current == *t && current.status == TaskStatus::Ready && worker(conn,&current)? == admission.attempt && launch_allowed(&run), "Stale verification");
            Self::require_candidate(conn,&run,rev)?;
            let identity = hash((id,tid,admission.attempt,rev,&admission.binding,replaced,&results))?;
            conn.execute("INSERT INTO verification_proofs(run_id,task_id,attempt_id,revision,binding,replaced,results,evidence_id) VALUES(?,?,?,?,?,?,?,?)",
                params![id,tid,admission.attempt,rev,admission.binding,replaced,results,identity])?;
            Self::receive_new(conn,run,tid,DeliveryOutcome::DiskVerified,DeliveryOptions {
                rev: Some(rev), next_action: next, ..Default::default()
            })
        })?;
        self.mark_delivery_acked(id, epoch, did)?;
        Ok(scheduled)
    }
}

pub(super) fn proof(
    conn: &Connection,
    run: &RunRecord,
    t: &TaskRecord,
    rev: &str,
    fields: Option<&mut Value>,
) -> Result<()> {
    checked_rows(conn, run, t, rev, fields).map(|_| ())
}

fn checked_rows(
    conn: &Connection,
    run: &RunRecord,
    t: &TaskRecord,
    rev: &str,
    mut fields: Option<&mut Value>,
) -> Result<(i64, String, Vec<ResultRow>)> {
    let (contract, _, binding) = pinned(conn, run, t)?;
    let attempt = worker(conn, t)?;
    let id = &t.run_id;
    let tid = t.task_id;
    ensure!(
        t.reported_rev.as_deref() == Some(rev),
        "Unreported revision"
    );
    let (results,replaced,identity): (String,bool,String) = conn.query_row(
        "SELECT results,replaced,evidence_id FROM verification_proofs WHERE run_id=? AND task_id=? AND attempt_id=? AND revision=? AND binding=?",
        (id,tid,attempt,rev,&binding),|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    ensure!(
        identity == hash((id, tid, attempt, rev, &binding, replaced, &results))?,
        "Invalid evidence identity"
    );
    let rows: Vec<ResultRow> = serde_json::from_str(&results)?;
    ensure!(
        rows.len() == contract.checks.len()
            && (!replaced
                || contract
                    .replacement
                    .as_ref()
                    .is_some_and(|r| r.revision == rev)),
        "Incomplete checks or missing approval"
    );
    let (mut minimum, mut executed) = (0u64, 0u64);
    for (c, row) in contract.checks.iter().zip(&rows) {
        ensure!(
            row.id == c.id
                && row.kind == c.kind
                && row.command == hash(&c.argv)?
                && row.exit == 0
                && row.counts.executed >= c.minimum_executed
                && row.counts.required_passed == c.required_tests
                && [&row.stdout, &row.stderr]
                    .iter()
                    .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid check evidence"
        );
        minimum += u64::from(c.minimum_executed);
        executed += u64::from(row.counts.executed);
    }
    if let Some(f) = fields.as_mut() {
        // Index zero is the mandatory disk gate, including for legacy disk-only tasks.
        let ids: Vec<_> = (0..=rows.len()).collect();
        f["required"] = json!(ids);
        f["observed"] = json!(ids);
        f["attempt"] = attempt.into();
        f["resultRev"] = rev.into();
        f["green"] = true.into();
        f["minimum"] = minimum.into();
        f["executed"] = executed.into();
        f["unchanged"] = (!replaced).into();
        f["approval"] = if replaced {
            json!({"from":"human","rev":rev})
        } else {
            Value::Null
        };
        f["reason"] = replaced.into();
        f["substitute"] = replaced.into();
    }
    Ok((attempt, identity, rows))
}

// A public delivery with a revision alone is not a managed reviewer receipt.
// Attempt order, not task ID, identifies the final reviewed checkout.
pub(super) fn managed_revision(
    conn: &Connection,
    run_id: &str,
    tid: Option<i64>,
) -> Result<Option<String>> {
    if !has_table(conn, "turn_receipts")? {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT json_extract(o.payload_json,'$.launchRev')
         FROM attempts a JOIN outbox_actions o USING(run_id,action_id)
         JOIN turn_receipts USING(run_id,action_id)
         WHERE a.run_id=?1 AND (?2 IS NULL OR a.task_id=?2) AND a.role='reviewer'
           AND a.attempt_id=(SELECT MAX(b.attempt_id) FROM attempts b
                             WHERE b.run_id=a.run_id AND b.task_id=a.task_id)
           AND a.status='exited' AND a.outcome='pass' AND o.status='confirmed'
         ORDER BY a.attempt_id DESC LIMIT 1",
            (run_id, tid),
            |r| r.get(0),
        )
        .optional()?)
}

// `pass_rev` hashes uncommitted content under the old HEAD, so a commit cannot reproduce it.
// The tree can be compared after the commit. Databases without this table stay valid.
pub(super) fn record_pass_tree(
    conn: &Connection,
    id: &str,
    tid: i64,
    rev: &str,
    tree: &str,
) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS pass_trees(
            run_id TEXT NOT NULL, task_id INTEGER NOT NULL, revision TEXT NOT NULL, tree_id TEXT NOT NULL,
            PRIMARY KEY(run_id,task_id),
            FOREIGN KEY(run_id,task_id) REFERENCES tasks(run_id,task_id) ON DELETE CASCADE)",
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO pass_trees(run_id,task_id,revision,tree_id) VALUES(?,?,?,?)",
        (id, tid, rev, tree),
    )?;
    Ok(())
}

impl StateStore {
    /// Trees of the PASSes that still stand; a task passed by an older engine has none.
    pub(crate) fn pass_trees(&self, id: &str) -> Result<BTreeMap<i64, String>> {
        let conn = self.connect()?;
        if !has_table(&conn, "pass_trees")? {
            return Ok(BTreeMap::new());
        }
        let mut stmt = conn.prepare(
            "SELECT p.task_id,p.tree_id FROM pass_trees p JOIN tasks t USING(run_id,task_id)
             WHERE p.run_id=? AND p.revision=t.pass_rev",
        )?;
        let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn pending_pass<'a>(
        &self,
        tasks: &'a [TaskRecord],
    ) -> Result<Option<&'a TaskRecord>> {
        for t in tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Verified && t.pass_rev.is_some())
        {
            if managed_revision(&self.connect()?, &t.run_id, Some(t.task_id))? == t.pass_rev {
                return Ok(Some(t));
            }
        }
        Ok(None)
    }

    pub(crate) fn check_receipts(
        &self,
        run: &RunRecord,
        tasks: &[TaskRecord],
    ) -> Result<Vec<Value>> {
        let mut receipts = Vec::new();
        let conn = self.connect()?;
        if !has_table(&conn, "verification_proofs")? {
            return Ok(receipts);
        }
        for t in tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::Verified | TaskStatus::Done))
        {
            let Some(rev) = t.verified_rev.as_deref() else {
                continue;
            };
            // Legacy or incomplete records remain inspectable, but never acquire a PASS receipt.
            let Ok((attempt, identity, rows)) = checked_rows(&conn, run, t, rev, None) else {
                receipts.push(json!({"task_id":t.task_id, "revision":rev, "verdict":"BLOCKED"}));
                continue;
            };
            for row in rows {
                receipts.push(
                    json!({"schema_version":1, "task_id":t.task_id,"attempt_id":attempt,
                    "revision":rev,"check_id":row.id,"kind":row.kind,"exit_code":row.exit,
                    "executed":row.counts.executed,"ignored":row.counts.ignored,
                    "evidence_id":identity,"verdict":"PASS"}),
                );
            }
        }
        Ok(receipts)
    }
}

pub(super) fn require_review(conn: &Connection, run: &RunRecord, tid: i64) -> Result<()> {
    let t = task(conn, &run.run_id, tid)?;
    let rev = t
        .verified_rev
        .as_deref()
        .context("Missing verified revision")?;
    proof(conn, run, &t, rev, None)?;
    Ok(())
}
