/-
Chaldea `chal:run` coordinator model.

Sources: `docs/workflow.md` ("State and ownership" stateDiagram, "Disk gate and three-party
verification", "Review convergence and cap") and `skills/run/SKILL.md`. The owner adopted the model's
readings F1 to F6 on 2026-12-09, so the diagram and the model now agree; see `formal/README.md`.

`chaldea-verify` fails when the workflow diagram no longer has this SHA-256; update the model
and this line together.
workflow-diagram-sha256: 595be61341f999492b05c39d4194e69036c962f667dbecca21c6f82bb3f9a3bf
-/
namespace Chaldea

/-- Revision identity: head SHA plus relevant dirty-content hash, abstracted to a number. -/
abbrev Rev := Nat

inductive Role where
  | coordinator | worker | reviewer | human
  deriving DecidableEq, Repr, Inhabited

/-- `delivery` is an authorized commit/PR or, under local-only authority, the fixed local
snapshot that the reviewer reads. -/
inductive Phase where
  | instructionReceived | milestoneSelection | development | verificationGate
  | delivery | reviewCycle | repair | revalidation | completionDecision
  | nextMilestone | escalation | finished
  deriving DecidableEq, Repr, Inhabited

inductive Verdict where
  | pass | conditionalPass | requestChanges
  deriving DecidableEq, Repr, Inhabited

inductive Ev where
  /-- Scope and authority fixed by the user. -/
  | scopeFixed
  /-- Dependencies and DoD ready. -/
  | dodReady
  /-- One coordinator disk inspection of the saved content. -/
  | observe (r : Rev)
  /-- Coordinator-confirmed required checks at `r`: `none` when all pass, otherwise the
  signature of the failure, so that "identical" failures can be counted. -/
  | checks (r : Rev) (failure : Option Nat)
  /-- Commit/PR or approved local snapshot fixed for review. -/
  | deliver
  /-- Independent reviewer verdict for review round `n` on revision `r`. -/
  | verdict (n : Nat) (r : Rev) (v : Verdict)
  /-- Separately granted merge authority. -/
  | grantMerge
  | merge
  /-- Three-party evidence and the remaining final gates confirmed. -/
  | confirmComplete
  /-- Whether an approved queue remains. -/
  | queue (more : Bool)
  /-- The user's new scope decision after escalation. -/
  | newScope
  /-- Worker report (`worker_done`) for revision `r`: one of the three parties, never enough
  on its own. -/
  | workerDone (r : Rev)
  deriving DecidableEq, Repr, Inhabited

structure St where
  phase : Phase
  milestone : Nat
  /-- Independent verdicts received in this milestone. -/
  round : Nat
  /-- Last observed revision. -/
  head : Option Rev
  /-- One fresh observation of `head` was made since the last change or reset. -/
  primed : Bool
  /-- Two fresh consecutive observations of `head` matched. -/
  stable : Bool
  verifiedAt : Option Rev
  passAt : Option Rev
  /-- Consecutive required-check failures with the same signature `failSig`. -/
  failures : Nat
  failSig : Option Nat
  /-- Revision named by the latest worker report. -/
  reportedAt : Option Rev
  mergeAuthority : Bool
  mergedAt : Option Rev
  completions : Nat
  deriving DecidableEq, Repr, Inhabited

def St.init : St :=
  { phase := .instructionReceived, milestone := 0, round := 0, head := none, primed := false,
    stable := false, verifiedAt := none, passAt := none, failures := 0, failSig := none,
    reportedAt := none, mergeAuthority := false, mergedAt := none, completions := 0 }

def maxRounds : Nat := 3
def maxFailures : Nat := 3

/-- Phases whose evidence a content change invalidates. -/
def Phase.postDelivery : Phase → Bool
  | .delivery | .reviewCycle | .completionDecision => true
  | _ => false

/-- Phase reached when saved content becomes stable. -/
def Phase.onStable : Phase → Phase
  | .development => .verificationGate
  | .repair => .revalidation
  | p => p

/-- Requested repairs or retries need two fresh matching observations and fresh checks. -/
def St.unsettle (s : St) : St :=
  { s with primed := false, stable := false, verifiedAt := none, passAt := none }

def St.failCount (s : St) (sig : Nat) : Nat :=
  if s.failSig = some sig then s.failures + 1 else 1

/-- A new milestone identity: the only transition that resets the review round. -/
def St.nextMilestone (s : St) : St :=
  { s.unsettle with phase := .milestoneSelection, milestone := s.milestone + 1, round := 0,
                    failures := 0, failSig := none, reportedAt := none,
                    mergeAuthority := false, mergedAt := none }

/-- The coordinator transition function. An event that is not allowed for this sender in this
state leaves the state unchanged. -/
def step (s : St) (who : Role) : Ev → St
  | .scopeFixed =>
    if who = .human ∧ s.phase = .instructionReceived then
      { s with phase := .milestoneSelection } else s
  | .dodReady =>
    if who = .coordinator ∧ s.phase = .milestoneSelection then
      { s with phase := .development } else s
  | .observe r =>
    if who ≠ .coordinator then s
    else if s.head = some r then
      if s.primed then { s with stable := true, phase := s.phase.onStable }
      else { s with primed := true }
    else
      { s with head := some r, primed := true, stable := false, verifiedAt := none,
               passAt := none,
               phase := if s.phase.postDelivery then .revalidation else s.phase }
  | .checks r f =>
    if who = .coordinator ∧ s.head = some r ∧ s.stable = true ∧
        (s.phase = .verificationGate ∨ s.phase = .revalidation) then
      match f with
      | none => { s with verifiedAt := some r, failures := 0, failSig := none, phase := .delivery }
      | some sig =>
        { s.unsettle with
            failures := s.failCount sig, failSig := some sig,
            phase := if s.failCount sig ≥ maxFailures then .escalation
                     else if s.phase = .verificationGate then .development else .repair }
    else s
  | .deliver =>
    if who = .coordinator ∧ s.phase = .delivery then
      { s with phase := if s.round < maxRounds then .reviewCycle else .escalation }
    else s
  | .verdict n r v =>
    if who = .reviewer ∧ s.phase = .reviewCycle ∧ n = s.round + 1 ∧ s.head = some r then
      if v = .pass then { s with round := n, passAt := some r, phase := .completionDecision }
      else { s.unsettle with round := n, phase := if n < maxRounds then .repair else .escalation }
    else s
  | .grantMerge =>
    if who = .human then { s with mergeAuthority := true } else s
  | .merge =>
    if who = .coordinator ∧ s.phase = .completionDecision ∧ s.mergeAuthority = true ∧
        s.mergedAt = none then
      { s with mergedAt := s.head } else s
  | .confirmComplete =>
    if who = .coordinator ∧ s.phase = .completionDecision ∧ s.reportedAt = s.head then
      { s with phase := .nextMilestone, completions := s.completions + 1 } else s
  | .queue more =>
    if who = .coordinator ∧ s.phase = .nextMilestone then
      (if more then s.nextMilestone else { s with phase := .finished }) else s
  | .newScope =>
    if who = .human ∧ s.phase = .escalation then s.nextMilestone else s
  | .workerDone r =>
    if who = .worker then { s with reportedAt := some r } else s

/-- Run a trace of `(sender, event)` pairs. -/
def run (s : St) (t : List (Role × Ev)) : St :=
  t.foldl (fun s p => step s p.1 p.2) s

/-! ## Invariants -/

structure Inv (s : St) : Prop where
  verified : ∀ r, s.verifiedAt = some r → s.head = some r ∧ s.stable = true
  passed : ∀ r, s.passAt = some r → s.verifiedAt = some r
  reviewing : s.phase = .delivery ∨ s.phase = .reviewCycle → ∃ r, s.verifiedAt = some r
  decision : s.phase = .completionDecision → ∃ r, s.passAt = some r
  roundCap : s.round ≤ maxRounds
  reviewRound : s.phase = .reviewCycle → s.round < maxRounds
  merged : s.mergedAt ≠ none → s.mergeAuthority = true
  primedStable : s.stable = true → s.primed = true

theorem inv_init : Inv St.init := by
  constructor <;> simp [St.init, maxRounds]

theorem inv_step {s : St} {who : Role} {e : Ev} (h : Inv s) : Inv (step s who e) := by
  obtain ⟨hv, hp, hr, hd, hc, hrr, hm, hps⟩ := h
  cases e with
  | observe r =>
    simp only [step]
    repeat' split
    all_goals first
      | exact ⟨hv, hp, hr, hd, hc, hrr, hm, hps⟩
      | (constructor <;> simp_all <;>
          (cases hph : s.phase <;> simp_all [Phase.onStable, Phase.postDelivery]))
  | verdict n r v =>
    simp only [step]
    split
    · rename_i hg
      obtain ⟨_, hph, _, hh⟩ := hg
      -- the reviewed revision is the verified one, because verification pins `head`
      obtain ⟨r', hr'⟩ := hr (Or.inr hph)
      have hrr' : r = r' := by simpa [hh] using (hv r' hr').1
      subst hrr'
      have := hrr hph
      split <;> (constructor <;> simp_all [St.unsettle, maxRounds]) <;>
        first | omega | (split <;> simp_all)
    · exact ⟨hv, hp, hr, hd, hc, hrr, hm, hps⟩
  | _ =>
    simp only [step]
    repeat' split
    all_goals
      first
      | exact ⟨hv, hp, hr, hd, hc, hrr, hm, hps⟩
      | (constructor <;> simp_all [St.nextMilestone, St.unsettle, maxRounds] <;> omega)
      | (constructor <;> simp_all [St.nextMilestone, St.unsettle, maxRounds] <;>
          (repeat' split) <;> simp_all)

inductive Reachable : St → Prop where
  | init : Reachable St.init
  | step {s : St} (who : Role) (e : Ev) : Reachable s → Reachable (step s who e)

theorem reachable_inv {s : St} (h : Reachable s) : Inv s := by
  induction h with
  | init => exact inv_init
  | step _ _ _ ih => exact inv_step ih

/-! ## Safety theorems -/

/-- Completion happens only through the coordinator, and only when the final PASS, every
required check, two fresh disk observations and the worker report refer to the same revision
(three-party evidence). -/
theorem completion_sound {s : St} {who : Role} {e : Ev} (h : Inv s)
    (hc : (step s who e).completions ≠ s.completions) :
    who = .coordinator ∧ s.phase = .completionDecision ∧
    ∃ r, s.head = some r ∧ s.stable = true ∧ s.verifiedAt = some r ∧ s.passAt = some r ∧
      s.reportedAt = some r := by
  cases e <;> simp only [step] at hc <;> (repeat' split at hc) <;>
    simp_all [St.nextMilestone, St.unsettle]
  obtain ⟨r, hr⟩ := h.decision (by simp_all)
  have hv := h.passed r hr
  have ⟨hh, hs⟩ := h.verified r hv
  exact ⟨r, hh, hs, hv, hr, by simp_all⟩

/-- A merge happens only through the coordinator, with separately granted authority, on the
revision that holds the final PASS and every required check. -/
theorem merge_sound {s : St} {who : Role} {e : Ev} {m : Rev} (h : Inv s)
    (hm : (step s who e).mergedAt = some m) (h0 : s.mergedAt = none) :
    who = .coordinator ∧ s.mergeAuthority = true ∧ s.head = some m ∧ s.stable = true ∧
    s.verifiedAt = some m ∧ s.passAt = some m := by
  cases e <;> simp only [step] at hm <;> (repeat' split at hm) <;>
    simp_all [St.nextMilestone, St.unsettle]
  obtain ⟨r, hr⟩ := h.decision (by simp_all)
  have hv := h.passed r hr
  have ⟨hh, hs⟩ := h.verified r hv
  simp_all

/-- The review round never exceeds three in any reachable state. -/
theorem round_cap {s : St} (h : Reachable s) : s.round ≤ maxRounds :=
  (reachable_inv h).roundCap

/-- The round goes down only when a new milestone identity starts. -/
theorem round_resets_only_with_new_milestone {s : St} {who : Role} {e : Ev}
    (h : (step s who e).round < s.round) :
    (step s who e).milestone = s.milestone + 1 := by
  cases e <;> simp only [step] at h ⊢ <;> (repeat' split at h) <;>
    simp_all [St.nextMilestone, St.unsettle] <;> omega

/-- Only the user grants merge authority; payloads from other roles cannot. -/
theorem authority_only_from_human {s : St} {who : Role} {e : Ev} (hw : who ≠ .human)
    (h : s.mergeAuthority = false) : (step s who e).mergeAuthority = false := by
  cases e <;> simp only [step] <;> (repeat' split) <;> simp_all [St.nextMilestone, St.unsettle]

/-- Without a user grant anywhere in the trace, nothing is ever merged. -/
theorem no_grant_no_merge (t : List (Role × Ev)) {s : St}
    (ht : (Role.human, Ev.grantMerge) ∉ t)
    (ha : s.mergeAuthority = false) (hm : s.mergedAt = none) :
    (run s t).mergedAt = none := by
  induction t generalizing s with
  | nil => simpa [run] using hm
  | cons p t ih =>
    obtain ⟨who, e⟩ := p
    simp only [List.mem_cons, not_or] at ht
    have hstep : (step s who e).mergeAuthority = false ∧ (step s who e).mergedAt = none := by
      cases e <;> simp only [step] <;> (repeat' split) <;>
        simp_all [St.nextMilestone, St.unsettle]
    exact ih ht.2 hstep.1 hstep.2

/-- A verdict from anyone but the independent reviewer changes nothing (no self-review). -/
theorem verdict_needs_reviewer {s : St} {who : Role} {n : Nat} {r : Rev} {v : Verdict}
    (hw : who ≠ .reviewer) : step s who (.verdict n r v) = s := by
  simp [step, hw]

/-- A redelivered verdict from another round changes nothing. -/
theorem stale_round_ignored {s : St} {who : Role} {n : Nat} {r : Rev} {v : Verdict}
    (hn : n ≠ s.round + 1) : step s who (.verdict n r v) = s := by
  simp [step, hn]

/-- A verdict for a revision other than the current one changes nothing. -/
theorem stale_revision_ignored {s : St} {who : Role} {n : Nat} {r : Rev} {v : Verdict}
    (hr : s.head ≠ some r) : step s who (.verdict n r v) = s := by
  simp [step, hr]

/-- A worker report only records the revision it names; it never moves the phase or supplies
disk, check or review evidence. -/
theorem worker_done_only_records {s : St} {who : Role} {r : Rev} :
    ∃ x, step s who (.workerDone r) = { s with reportedAt := x } := by
  simp only [step]
  split
  · exact ⟨some r, rfl⟩
  · exact ⟨s.reportedAt, rfl⟩

/-- After a non-PASS verdict the saved content is no longer stable: two fresh observations are
needed before revalidation, even when the revision did not change. -/
theorem nonpass_needs_fresh_observations {s : St} {who : Role} {n : Nat} {r : Rev}
    {v : Verdict} (hv : v ≠ .pass) (hch : step s who (.verdict n r v) ≠ s) :
    (step s who (.verdict n r v)).stable = false ∧
    (step s who (.verdict n r v)).primed = false := by
  simp only [step] at hch ⊢
  repeat' split at hch
  all_goals simp_all [St.unsettle]

/-- One observation after a reset never makes content stable. -/
theorem single_observation_not_stable {s : St} {who : Role} {r : Rev} (h : Inv s)
    (hp : s.primed = false) : (step s who (.observe r)).stable = false := by
  have hs : s.stable = false := by
    cases hst : s.stable
    · rfl
    · exact absurd (h.primedStable hst) (by simp [hp])
  simp only [step]
  repeat' split
  all_goals simp_all

/-- A failed required check also needs two fresh observations before the retry. -/
theorem failed_check_needs_fresh_observations {s : St} {who : Role} {r : Rev} {sig : Nat}
    (hch : step s who (.checks r (some sig)) ≠ s) :
    (step s who (.checks r (some sig))).stable = false ∧
    (step s who (.checks r (some sig))).primed = false := by
  simp only [step] at hch ⊢
  repeat' split at hch
  all_goals simp_all [St.unsettle]

/-- A new milestone starts without stable content, even on an unchanged revision. -/
theorem new_milestone_needs_fresh_observations {s : St} {who : Role} {e : Ev}
    (h : (step s who e).milestone = s.milestone + 1) :
    (step s who e).stable = false ∧ (step s who e).primed = false := by
  cases e <;> simp only [step] at h ⊢ <;> (repeat' split at h) <;>
    simp_all [St.nextMilestone, St.unsettle]

/-- Only the worker records a worker report; any other role can at most clear it with a new
milestone. -/
theorem only_worker_reports {s : St} {who : Role} {e : Ev} (hw : who ≠ .worker)
    (h : (step s who e).reportedAt ≠ s.reportedAt) : (step s who e).reportedAt = none := by
  cases e <;> simp only [step] at h ⊢ <;> (repeat' split at h) <;>
    simp_all [St.nextMilestone, St.unsettle]

/-- CONDITIONAL PASS never reaches the completion decision. -/
theorem conditional_pass_not_final {s : St} {who : Role} {n : Nat} {r : Rev}
    (h : s.phase ≠ .completionDecision) :
    (step s who (.verdict n r .conditionalPass)).phase ≠ .completionDecision := by
  simp only [step]; (repeat' split) <;> simp_all

/-- F1: a new scope decision after escalation opens a new milestone identity with round 0. -/
theorem escalation_reopens {s : St} (h : s.phase = .escalation) :
    step s .human .newScope = s.nextMilestone ∧ s.nextMilestone.round = 0 := by
  simp [step, h, St.nextMilestone]

/-- F2: a delivery at the round cap, such as a content change after a round-3 PASS, escalates
because no fourth verdict exists. -/
theorem capped_delivery_escalates {s : St} (h : s.phase = .delivery) (hr : s.round = maxRounds) :
    (step s .coordinator .deliver).phase = .escalation := by
  simp [step, h, hr, maxRounds]

/-! ## D042: managed review and completion

Each authorization samples the owning run's ledger in its own transaction. A prepared
action, a previous owner's admission and a durable verdict are not session clearance. -/
namespace SessionGate

inductive State where
  | openSession | reconciled | closing | unconfirmed | closed
  deriving DecidableEq

inductive Boundary where
  | enqueue | dispatch | launch | handoff | completeTask | completeRun
  deriving DecidableEq

def finalGate : Boundary → Bool
  | .completeTask | .completeRun => true
  | _ => false

def allows (b : Boundary) : State → Bool
  | .closed => true
  | .openSession => !(finalGate b)
  | _ => false

def admit (b : Boundary) (ledger : List State) : Bool := ledger.all (allows b)

theorem admission_sound {b : Boundary} {ledger : List State} (h : admit b ledger = true)
    {q : State} (hq : q ∈ ledger) :
    q = .closed ∨ (q = .openSession ∧ finalGate b = false) := by
  have ha := (List.all_eq_true.mp h) q hq
  cases q <;> simp_all [allows]

theorem completion_requires_closure {b : Boundary} {ledger : List State}
    (hf : finalGate b = true) (h : admit b ledger = true) :
    ∀ q ∈ ledger, q = .closed := by
  intro q hq
  simpa [hf] using admission_sound h hq

-- A blocked boundary preserves the saved evidence and the current round for recovery.
def advance (s : St) (ledger : List State) (b : Boundary) : St :=
  if admit b ledger then
    match b with
    | .enqueue => step s .coordinator .deliver
    | .completeTask => step s .coordinator .confirmComplete
    | .completeRun => step s .coordinator (.queue false)
    | _ => s
  else s

example : admit .enqueue [.openSession, .closed] = true := by decide
example : admit .dispatch [.reconciled] = false := by decide
example : admit .launch [.closing] = false := by decide
example : admit .handoff [.unconfirmed] = false := by decide
example (s : St) : advance s [.reconciled] .enqueue = s := by rfl
example (s : St) : advance s [.openSession] .completeTask = s := by rfl
example (s : St) : advance s [.unconfirmed] .completeRun = s := by rfl

-- A late cleanup hold may outlive the reviewed checkout, even after task completion.
def resumeFinal (s : St) (ledger : List State) (disk : Rev) : Bool :=
  admit .completeRun ledger && s.passAt == some disk

theorem recovered_candidate {s : St} {ledger : List State} {disk : Rev}
    (h : resumeFinal s ledger disk = true) :
    s.passAt = some disk ∧ ∀ q ∈ ledger, q = .closed := by
  simp only [resumeFinal, Bool.and_eq_true, beq_iff_eq] at h
  exact ⟨h.2, completion_requires_closure rfl h.1⟩

end SessionGate

/-! ## Non-vacuity: the safety theorems do not hold merely because nothing can happen -/

def happyPath : List (Role × Ev) :=
  [(.human, .scopeFixed), (.coordinator, .dodReady), (.coordinator, .observe 7),
   (.coordinator, .observe 7), (.coordinator, .checks 7 none), (.coordinator, .deliver),
   (.reviewer, .verdict 1 7 .pass), (.worker, .workerDone 7), (.coordinator, .confirmComplete)]

example : (run St.init happyPath).completions = 1 := by decide

-- Cleanup after PASS permits completion without another review.
example :
    let passed := run St.init happyPath.dropLast
    let held := SessionGate.advance passed [.openSession] .completeTask
    let done := SessionGate.advance held [.closed] .completeTask
    held.completions = 0 ∧ done.completions = 1 ∧ done.round = 1 ∧
      SessionGate.resumeFinal done [.closed] 7 = true ∧
      SessionGate.resumeFinal done [.closed] 8 = false ∧
      (SessionGate.advance done [.closed] .completeRun).phase = .finished := by decide

/-- Without the worker report the same trace does not complete. -/
example : (run St.init (happyPath.filter (·.1 ≠ .worker))).completions = 0 := by decide

/-- Merge needs the user's grant; with it, the PASS revision is merged. -/
example : (run St.init (happyPath.dropLast ++
    [(.human, .grantMerge), (.coordinator, .merge)])).mergedAt = some 7 := by decide

/-- Three non-PASS verdicts escalate. -/
example : (run St.init
    [(.human, .scopeFixed), (.coordinator, .dodReady), (.coordinator, .observe 1),
     (.coordinator, .observe 1), (.coordinator, .checks 1 none), (.coordinator, .deliver),
     (.reviewer, .verdict 1 1 .requestChanges), (.coordinator, .observe 2),
     (.coordinator, .observe 2), (.coordinator, .checks 2 none), (.coordinator, .deliver),
     (.reviewer, .verdict 2 2 .conditionalPass), (.coordinator, .observe 3),
     (.coordinator, .observe 3), (.coordinator, .checks 3 none), (.coordinator, .deliver),
     (.reviewer, .verdict 3 3 .requestChanges)]).phase = .escalation := by decide

/-- Re-review of an unchanged revision (a triaged false positive) needs two fresh observations. -/
example : (run St.init
    [(.human, .scopeFixed), (.coordinator, .dodReady), (.coordinator, .observe 1),
     (.coordinator, .observe 1), (.coordinator, .checks 1 none), (.coordinator, .deliver),
     (.reviewer, .verdict 1 1 .requestChanges), (.coordinator, .observe 1)]).phase = .repair := by
  decide

end Chaldea
