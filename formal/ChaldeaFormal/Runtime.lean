/-
Chaldea unattended orchestration runtime model (Issue #9 / D032).

Models the single-host optional run manager that wraps `chal:run` across terminal closures and
process restarts:
- monotonic coordinator lease epochs (fencing stale owners);
- single-writer exclusion on a worktree (no dual writers before confirmed exit);
- atomic receive-record + next-action outbox scheduling committed before ACK;
- crash-after-send outbox reconciliation (`dispatchedUnknown` -> `confirmed | reconcileHold | failed`)
  with USD/cost budget exhaustion support;
- role- and path-scoped write enforcement (reviewers and out-of-scope paths cannot mutate);
- per-task consolidated decision gates that leave independent tasks unblocked, with distinct
  `rejected` status so rejecting a blocked task NEVER satisfies `done` or `completeRun`;
- review-rework, check-failure escalation, hard budget, and cancellation termination;
- Orca observation decoupling (closing Orca never cancels a run).

`formal/ChaldeaFormal/Run.lean` remains the pinned `chal:run` phase model (D022).
-/
namespace Chaldea.Runtime

abbrev TaskId := Nat
abbrev AttemptId := Nat
abbrev DeliveryId := Nat
abbrev ActionId := Nat
abbrev Epoch := Nat
abbrev Rev := Nat

inductive Actor where
  | human | manager | worker | reviewer | orca
  deriving DecidableEq, Repr, Inhabited

inductive RunStatus where
  | active | completed | escalated | cancelled | budgetExhausted
  deriving DecidableEq, Repr, Inhabited

/-- `rejected` is a terminal non-completed task state (human rejected a blocked decision).
Only `.done` satisfies three-party completion and `allTasksDone`. -/
inductive TaskStatus where
  | ready | running | blockedDecision | verified | done | rejected
  deriving DecidableEq, Repr, Inhabited

inductive OutboxStatus where
  | prepared | dispatchedUnknown | confirmed | reconcileHold | failed
  deriving DecidableEq, Repr, Inhabited

inductive ActionKind where
  | workerTurn | reviewerTurn | coordinatorTurn
  deriving DecidableEq, Repr, Inhabited

/-- The manager projects ordered contract/result identities, not log text. `green` includes
known exit, required test identities, no required skips, and the post-command audit. -/
structure Evidence where
  resultRev : Rev
  attempt : AttemptId
  required : List Nat
  observed : List Nat
  green : Bool
  minimum : Nat
  executed : Nat
  unchanged : Bool
  approval : Option (Actor × Rev)
  reason : Bool
  substitute : Bool
  deriving DecidableEq, Repr, Inhabited

def Evidence.valid (e : Evidence) (rev : Rev) : Bool :=
  e.resultRev == rev && !e.required.isEmpty && e.required == e.observed &&
  e.green && decide (e.minimum ≤ e.executed) &&
  (e.unchanged || (e.approval == some (.human, rev) && e.reason && e.substitute))

theorem no_self_relaxation {e : Evidence} {rev : Rev}
    (h : e.valid rev = true) (changed : e.unchanged = false) :
    e.approval = some (.human, rev) ∧ e.reason = true ∧ e.substitute = true := by
  simp [Evidence.valid, changed] at h
  grind

structure Certificate where
  rev : Rev
  evidence : Evidence
  valid : evidence.valid rev = true
  deriving DecidableEq, Repr

structure TaskRec where
  id : TaskId
  status : TaskStatus
  reportedRev : Option Rev
  certificate : Option Certificate := none
  reportAttempt : Option AttemptId := none
  passRev : Option Rev
  deriving DecidableEq, Repr, Inhabited

def TaskRec.verifiedRev (t : TaskRec) : Option Rev := t.certificate.map (·.rev)

theorem verified_requires_complete {t : TaskRec} {rev : Rev}
    (h : t.verifiedRev = some rev) :
    ∃ e : Evidence, e.resultRev = rev ∧ e.required = e.observed ∧ e.valid rev = true := by
  unfold TaskRec.verifiedRev at h
  cases hc : t.certificate with
  | none => simp [hc] at h
  | some c =>
    simp [hc] at h
    subst rev
    have hv := c.valid
    simp [Evidence.valid] at hv
    exact ⟨c.evidence, by grind, by grind, c.valid⟩

structure OutboxRec where
  actionId : ActionId
  taskId : TaskId
  kind : ActionKind
  epoch : Epoch
  status : OutboxStatus
  deriving DecidableEq, Repr, Inhabited

inductive DeliveryPayload where
  /-- Worker process confirmed exited on revision `rev` (with optional report). -/
  | workerExited (attempt : AttemptId) (rev : Rev) (reported : Bool)
  /-- Deterministic disk gate + required checks verified `rev`. -/
  | diskVerified (rev : Rev) (evidence : Evidence)
  /-- Independent read-only reviewer issued final PASS on `rev`. -/
  | reviewerPass (rev : Rev)
  /-- Harness reported permission denial; requires one consolidated human decision. -/
  | permissionDenied (attempt : AttemptId)
  /-- Harness reported rate limit and process confirmed exited. -/
  | rateLimited (attempt : AttemptId)
  deriving DecidableEq, Repr, Inhabited

inductive Ev where
  /-- Schedule a turn in the outbox (reserving budget atomically). -/
  | scheduleAction (ep : Epoch) (aid : ActionId) (tid : TaskId) (kind : ActionKind)
  /-- Send a prepared outbox action (transitions to `dispatchedUnknown`). -/
  | dispatchAction (ep : Epoch) (aid : ActionId) (attempt : AttemptId)
  /-- Reconcile a `dispatchedUnknown` action after restart/timeout by querying `actionId`.
  `costExhausted = true` marks the run `budgetExhausted` when USD budget is reached. -/
  | reconcileAction (ep : Epoch) (aid : ActionId) (outcome : Option Bool) (costExhausted : Bool)
  /-- Atomic transaction: deduplicate `did`, apply payload, optionally enqueue next action. -/
  | receiveDelivery (ep : Epoch) (did : DeliveryId) (tid : TaskId) (payload : DeliveryPayload)
      (nextAction : Option (ActionId × ActionKind))
  /-- Acknowledge a delivery only after it is persisted in `processedIds`. -/
  | sendAck (ep : Epoch) (did : DeliveryId)
  /-- Attempt to mutate worktree content for task `tid`. -/
  | writeAttempt (tid : TaskId) (inAllowedPaths : Bool) (newRev : Rev)
  /-- Record required-check failure; if `escalate = true`, blocks task with one open decision. -/
  | checkFailed (ep : Epoch) (tid : TaskId) (escalate : Bool)
  /-- Record non-PASS review verdict; returns to `ready` or escalates at round 3. -/
  | reviewChanges (ep : Epoch) (tid : TaskId) (escalate : Bool)
  /-- Confirm completion of task `tid` when three-party evidence agrees on one revision. -/
  | completeTask (ep : Epoch) (tid : TaskId)
  /-- Confirm run completion once all tasks are `.done` and no writer is active. -/
  | completeRun (ep : Epoch)
  /-- Human resolves a pending decision gate for task `tid`.
  `approved = false` transitions the task to `.rejected` (NEVER `.done`). -/
  | resolveDecision (tid : TaskId) (approved : Bool) (restoreVerified : Bool)
  /-- Human cancels the run. -/
  | cancelRun
  /-- Host restarts the run manager; increments lease epoch, fencing stale owners. -/
  | managerRestart
  /-- Orca attaches to observe the run. -/
  | orcaAttach
  /-- Orca window closes; decoupled from run cancellation. -/
  | orcaClose
  deriving DecidableEq, Repr, Inhabited

structure St where
  runStatus : RunStatus
  ownerEpoch : Epoch
  budgetMax : Nat
  turnsUsed : Nat
  worktreeRev : Rev
  activeWriter : Option (AttemptId × TaskId)
  tasks : List TaskRec
  outbox : List OutboxRec
  processedIds : List DeliveryId
  ackedIds : List DeliveryId
  decisions : List TaskId
  completions : Nat
  checkFailures : Nat
  orcaAttached : Bool
  deriving DecidableEq, Repr, Inhabited

def TaskRec.init (tid : TaskId) : TaskRec :=
  { id := tid, status := .ready, reportedRev := none, passRev := none }

def St.init (taskIds : List TaskId) (budget : Nat) : St :=
  { runStatus := .active, ownerEpoch := 1, budgetMax := budget, turnsUsed := 0, worktreeRev := 0,
    activeWriter := none, tasks := taskIds.map TaskRec.init, outbox := [], processedIds := [],
    ackedIds := [], decisions := [], completions := 0, checkFailures := 0, orcaAttached := false }

def findTask (tasks : List TaskRec) (tid : TaskId) : Option TaskRec :=
  tasks.find? (fun t => t.id == tid)

def mapTask (tasks : List TaskRec) (tid : TaskId) (f : TaskRec → TaskRec) : List TaskRec :=
  tasks.map fun t => if t.id == tid then f t else t

def findAction (ob : List OutboxRec) (aid : ActionId) : Option OutboxRec :=
  ob.find? (fun r => r.actionId == aid)

def hasAction (ob : List OutboxRec) (aid : ActionId) : Bool :=
  ob.any (fun r => r.actionId == aid)

def taskHasHeldAction (ob : List OutboxRec) (tid : TaskId) : Bool :=
  ob.any (fun r => r.taskId == tid && (r.status == .dispatchedUnknown || r.status == .reconcileHold))

def setActionStatus (ob : List OutboxRec) (aid : ActionId) (st : OutboxStatus) : List OutboxRec :=
  ob.map fun r => if r.actionId == aid then { r with status := st } else r

def addDecision (ds : List TaskId) (tid : TaskId) : List TaskId :=
  if tid ∈ ds then ds else tid :: ds

def removeDecision (ds : List TaskId) (tid : TaskId) : List TaskId :=
  ds.filter (· != tid)

def taskReadyForKind (t : TaskRec) : ActionKind → Bool
  | .workerTurn => t.status == .ready
  | .reviewerTurn => t.status == .verified && t.verifiedRev.isSome
  | .coordinatorTurn =>
    t.status != .done && t.status != .rejected && t.status != .blockedDecision

def taskHasThreeParty (t : TaskRec) : Bool :=
  match t.reportedRev, t.verifiedRev, t.passRev with
  | some r1, some r2, some r3 => r1 == r2 && r2 == r3
  | _, _, _ => false

def allTasksDone (tasks : List TaskRec) : Bool :=
  !tasks.isEmpty && tasks.all (fun t => t.status == .done)

/-- Append a prepared action if the run is active, budget remains, `aid` is fresh, task has no
unknown/held outbox action, and task state allows the requested action kind. -/
def tryEnqueue (s : St) (aid : ActionId) (tid : TaskId) (kind : ActionKind) : St :=
  if s.runStatus != .active then s
  else if hasAction s.outbox aid then s
  else if taskHasHeldAction s.outbox tid then s
  else if s.turnsUsed < s.budgetMax then
    match findTask s.tasks tid with
    | none => s
    | some t =>
      if !taskReadyForKind t kind then s
      else
        let rec_ : OutboxRec :=
          { actionId := aid, taskId := tid, kind := kind, epoch := s.ownerEpoch, status := .prepared }
        let nextTurns := s.turnsUsed + 1
        let nextStatus := if nextTurns == s.budgetMax then .budgetExhausted else s.runStatus
        { s with outbox := rec_ :: s.outbox, turnsUsed := nextTurns, runStatus := nextStatus }
  else { s with runStatus := .budgetExhausted }

/-- Apply one newly accepted delivery payload inside the same transaction as `processedIds`. -/
def applyPayload (s : St) (tid : TaskId) : DeliveryPayload → St
  | .workerExited attempt rev reported =>
    let writer' := match s.activeWriter with
      | some (a, t) => if a == attempt && t == tid then none else s.activeWriter
      | none => none
    let tasks' := mapTask s.tasks tid fun t =>
      if t.status == .running then
        { t with status := .ready, reportedRev := if reported then some rev else none,
                 reportAttempt := if reported then some attempt else none, certificate := none }
      else t
    { s with activeWriter := writer', tasks := tasks' }
  | .diskVerified rev evidence =>
    let tasks' := mapTask s.tasks tid fun t =>
      if h : evidence.valid rev = true ∧ t.status = .ready ∧ s.activeWriter = none ∧
          t.reportedRev = some rev ∧ t.reportAttempt = some evidence.attempt then
        { t with status := .verified, certificate := some ⟨rev, evidence, h.1⟩, passRev := none }
      else t
    { s with tasks := tasks' }
  | .reviewerPass rev =>
    let tasks' := mapTask s.tasks tid fun t =>
      if t.status == .verified && t.verifiedRev == some rev then
        { t with passRev := some rev }
      else t
    { s with tasks := tasks' }
  | .permissionDenied attempt =>
    let writer' := match s.activeWriter with
      | some (a, t) => if a == attempt && t == tid then none else s.activeWriter
      | none => none
    let tasks' := mapTask s.tasks tid fun t =>
      if t.status == .done || t.status == .rejected then t else { t with status := .blockedDecision }
    { s with activeWriter := writer', tasks := tasks', decisions := addDecision s.decisions tid }
  | .rateLimited attempt =>
    let writer' := match s.activeWriter with
      | some (a, t) => if a == attempt && t == tid then none else s.activeWriter
      | none => none
    let tasks' := mapTask s.tasks tid fun t =>
      if t.status == .running then { t with status := .ready } else t
    { s with activeWriter := writer', tasks := tasks' }

/-- Runtime transition function. Unauthorized, stale-epoch, or invalid events leave state unchanged. -/
def step (s : St) (who : Actor) : Ev → St
  | .scheduleAction ep aid tid kind =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ s.runStatus = .active then
      tryEnqueue s aid tid kind
    else s
  | .dispatchAction ep aid attempt =>
    if who = .manager ∧ ep = s.ownerEpoch ∧
        (s.runStatus = .active ∨ s.runStatus = .budgetExhausted) then
      match findAction s.outbox aid with
      | some rec_ =>
        if rec_.status = .prepared then
          match rec_.kind with
          | .workerTurn =>
            if s.activeWriter = none then
              match findTask s.tasks rec_.taskId with
              | some t =>
                if t.status = .ready then
                  { s with
                    activeWriter := some (attempt, rec_.taskId),
                    tasks := mapTask s.tasks rec_.taskId (fun x => { x with status := .running }),
                    outbox := setActionStatus s.outbox aid .dispatchedUnknown }
                else s
              | none => s
            else s
          | .reviewerTurn =>
            if s.activeWriter = none then
              match findTask s.tasks rec_.taskId with
              | some t =>
                if t.status = .verified then
                  { s with outbox := setActionStatus s.outbox aid .dispatchedUnknown }
                else s
              | none => s
            else s
          | .coordinatorTurn =>
            { s with outbox := setActionStatus s.outbox aid .dispatchedUnknown }
        else s
      | none => s
    else s
  | .reconcileAction ep aid outcome costExhausted =>
    if who = .manager ∧ ep = s.ownerEpoch then
      match findAction s.outbox aid with
      | some rec_ =>
        if rec_.status = .dispatchedUnknown then
          let nextSt := match outcome with
            | some true => OutboxStatus.confirmed
            | some false => OutboxStatus.failed
            | none => OutboxStatus.reconcileHold
          let nextRun :=
            if costExhausted && s.runStatus == .active then RunStatus.budgetExhausted else s.runStatus
          { s with outbox := setActionStatus s.outbox aid nextSt, runStatus := nextRun }
        else s
      | none => s
    else s
  | .receiveDelivery ep did tid payload nextAction =>
    if who = .manager ∧ ep = s.ownerEpoch then
      if did ∈ s.processedIds then s
      else
        let s1 := applyPayload { s with processedIds := did :: s.processedIds } tid payload
        match nextAction with
        | none => s1
        | some (aid, kind) => tryEnqueue s1 aid tid kind
    else s
  | .sendAck ep did =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ did ∈ s.processedIds then
      if did ∈ s.ackedIds then s else { s with ackedIds := did :: s.ackedIds }
    else s
  | .writeAttempt tid inAllowedPaths newRev =>
    if who = .worker ∧ (s.runStatus = .active ∨ s.runStatus = .budgetExhausted) ∧
        inAllowedPaths = true then
      match s.activeWriter with
      | some (_, activeTid) =>
        if activeTid = tid then { s with worktreeRev := newRev } else s
      | none => s
    else s
  | .checkFailed ep tid escalate =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ s.activeWriter = none then
      match findTask s.tasks tid with
      | some t =>
        if t.status = .done ∨ t.status = .rejected then s
        else
          let tasks' := mapTask s.tasks tid fun x =>
            if x.status == .done || x.status == .rejected then x
            else { x with
              status := if escalate then .blockedDecision else .ready,
              certificate := none, reportAttempt := none, passRev := none }
          let ds' := if escalate then addDecision s.decisions tid else s.decisions
          { s with tasks := tasks', decisions := ds', checkFailures := s.checkFailures + 1 }
      | none => s
    else s
  | .reviewChanges ep tid escalate =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ s.activeWriter = none then
      match findTask s.tasks tid with
      | some t =>
        if t.status = .verified then
          let tasks' := mapTask s.tasks tid fun x =>
            if x.status == .verified then
              { x with
                status := if escalate then .blockedDecision else .ready,
                reportedRev := none, certificate := none, reportAttempt := none, passRev := none }
            else x
          let ds' := if escalate then addDecision s.decisions tid else s.decisions
          { s with tasks := tasks', decisions := ds', checkFailures := s.checkFailures + 1 }
        else s
      | none => s
    else s
  | .completeTask ep tid =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ s.activeWriter = none then
      match findTask s.tasks tid with
      | some t =>
        if t.status == .verified && taskHasThreeParty t then
          { s with tasks := mapTask s.tasks tid (fun x =>
              if x.status == .verified && taskHasThreeParty x
              then { x with status := .done } else x) }
        else s
      | none => s
    else s
  | .completeRun ep =>
    if who = .manager ∧ ep = s.ownerEpoch ∧ s.runStatus ≠ .completed ∧
        s.runStatus ≠ .cancelled ∧ s.activeWriter = none ∧ allTasksDone s.tasks then
      { s with runStatus := .completed, completions := s.completions + 1 }
    else s
  | .resolveDecision tid approved restoreVerified =>
    if who = .human ∧ tid ∈ s.decisions then
      let tasks' := mapTask s.tasks tid fun t =>
        if t.status == .blockedDecision then
          let nextSt :=
            if !approved then TaskStatus.rejected
            else if restoreVerified && t.verifiedRev.isSome then TaskStatus.verified
            else TaskStatus.ready
          { t with status := nextSt }
        else t
      { s with tasks := tasks', decisions := removeDecision s.decisions tid }
    else s
  | .cancelRun =>
    if who = .human ∧ s.runStatus ≠ .completed then
      { s with runStatus := .cancelled }
    else s
  | .managerRestart =>
    if who = .manager then
      { s with ownerEpoch := s.ownerEpoch + 1 }
    else s
  | .orcaAttach =>
    if who = .orca then { s with orcaAttached := true } else s
  | .orcaClose =>
    if who = .orca then { s with orcaAttached := false } else s

def run (s : St) (t : List (Actor × Ev)) : St :=
  t.foldl (fun s p => step s p.1 p.2) s

/-! ## Helper lemmas -/

private theorem mem_map_actionId_of_hasAction {ob : List OutboxRec} {aid : ActionId} :
    hasAction ob aid = true ↔ aid ∈ ob.map (·.actionId) := by
  induction ob with
  | nil => simp [hasAction]
  | cons r rs ih =>
    simp only [hasAction, List.any_cons, Bool.or_eq_true, beq_iff_eq, List.map_cons, List.mem_cons]
    constructor
    · intro h
      cases h with
      | inl heq => exact Or.inl heq.symm
      | inr htail => exact Or.inr (ih.mp htail)
    · intro h
      cases h with
      | inl heq => exact Or.inl heq.symm
      | inr htail => exact Or.inr (ih.mpr htail)

private theorem map_actionId_setActionStatus (ob : List OutboxRec) (aid : ActionId)
    (st : OutboxStatus) :
    (setActionStatus ob aid st).map (·.actionId) = ob.map (·.actionId) := by
  simp only [setActionStatus, List.map_map]
  apply List.map_congr_left
  intro r _
  dsimp
  by_cases h : r.actionId = aid <;> simp [h]

private theorem nodup_addDecision {ds : List TaskId} {tid : TaskId} (h : ds.Nodup) :
    (addDecision ds tid).Nodup := by
  unfold addDecision
  split
  · exact h
  · exact List.nodup_cons.mpr ⟨‹_›, h⟩

private theorem nodup_removeDecision {ds : List TaskId} {tid : TaskId} (h : ds.Nodup) :
    (removeDecision ds tid).Nodup := by
  unfold removeDecision
  exact h.filter _

private theorem findTask_mapTask_ne {tasks : List TaskRec} {tid other : TaskId}
    {f : TaskRec → TaskRec} (hne : other ≠ tid) (hf : ∀ t, (f t).id = t.id) :
    findTask (mapTask tasks tid f) other = findTask tasks other := by
  induction tasks with
  | nil => rfl
  | cons t ts ih =>
    simp only [findTask, mapTask, List.map_cons, List.find?_cons]
    by_cases ht : t.id = tid
    · have hne1 : (f t).id ≠ other := by rw [hf, ht]; exact Ne.symm hne
      have hne2 : t.id ≠ other := by rw [ht]; exact Ne.symm hne
      have hbt : (t.id == tid) = true := beq_iff_eq.mpr ht
      simp only [hbt, ↓reduceIte, beq_false_of_ne hne1, beq_false_of_ne hne2]
      exact ih
    · simp only [beq_false_of_ne ht, Bool.false_eq_true, ↓reduceIte]
      cases hmatch : (t.id == other)
      · exact ih
      · rfl

private theorem mapTask_preserves_doneThreeParty {tasks : List TaskRec} {tid : TaskId}
    {f : TaskRec → TaskRec}
    (h : ∀ t ∈ tasks, t.status = .done → taskHasThreeParty t = true)
    (hf : ∀ t, (t.status = .done → taskHasThreeParty t = true) →
      (f t).status = .done → taskHasThreeParty (f t) = true) :
    ∀ t ∈ mapTask tasks tid f, t.status = .done → taskHasThreeParty t = true := by
  intro t ht hdone
  unfold mapTask at ht
  obtain ⟨orig, horig, heq⟩ := List.mem_map.mp ht
  subst heq
  by_cases hid : (orig.id == tid) = true
  · simp only [hid, ↓reduceIte] at hdone ⊢
    exact hf orig (h orig horig) hdone
  · simp only [hid, Bool.false_eq_true, ↓reduceIte] at hdone ⊢
    exact h orig horig hdone

private theorem applyPayload_preserves_meta (s : St) (tid : TaskId) (p : DeliveryPayload) :
    (applyPayload s tid p).ownerEpoch = s.ownerEpoch ∧
    (applyPayload s tid p).runStatus = s.runStatus ∧
    (applyPayload s tid p).turnsUsed = s.turnsUsed ∧
    (applyPayload s tid p).budgetMax = s.budgetMax ∧
    (applyPayload s tid p).outbox = s.outbox ∧
    (s.activeWriter = none → (applyPayload s tid p).activeWriter = none) := by
  cases p <;> (refine ⟨rfl, rfl, rfl, rfl, rfl, fun h => ?_⟩; simp [applyPayload, h])

private theorem tryEnqueue_preserves_epoch_writer_tasks (s : St) (aid : ActionId) (tid : TaskId)
    (kind : ActionKind) :
    (tryEnqueue s aid tid kind).ownerEpoch = s.ownerEpoch ∧
    (tryEnqueue s aid tid kind).activeWriter = s.activeWriter ∧
    (tryEnqueue s aid tid kind).tasks = s.tasks := by
  unfold tryEnqueue
  by_cases h1 : (s.runStatus != .active) = true
  · simp [h1]
  · simp only [h1]
    by_cases h2 : hasAction s.outbox aid = true
    · simp [h2]
    · simp only [h2]
      by_cases h2b : taskHasHeldAction s.outbox tid = true
      · simp [h2b]
      · simp only [h2b]
        by_cases h3 : s.turnsUsed < s.budgetMax
        · simp only [h3, ↓reduceIte]
          cases findTask s.tasks tid with
          | none => exact ⟨rfl, rfl, rfl⟩
          | some t =>
            simp only
            by_cases h4 : (!taskReadyForKind t kind) = true
            · simp [h4]
            · simp [h4]
        · simp [h3]

/-! ## Reachability and core invariants -/

structure Inv (s : St) : Prop where
  budget : s.turnsUsed ≤ s.budgetMax
  ackPersisted : ∀ d, d ∈ s.ackedIds → d ∈ s.processedIds
  outboxUnique : (s.outbox.map (·.actionId)).Nodup
  decisionsUnique : s.decisions.Nodup
  completionOnce : s.completions ≤ 1
  completedMatches : s.completions = 1 ↔ s.runStatus = .completed
  doneThreeParty : ∀ t ∈ s.tasks, t.status = .done → taskHasThreeParty t = true

theorem inv_init (taskIds : List TaskId) (budget : Nat) : Inv (St.init taskIds budget) := by
  refine ⟨by simp [St.init], by simp [St.init], by simp [St.init], by simp [St.init],
    by simp [St.init], by simp [St.init], ?_⟩
  intro t ht hdone
  simp only [St.init, List.mem_map] at ht
  obtain ⟨tid, _, heq⟩ := ht
  subst heq
  simp [TaskRec.init] at hdone

private theorem inv_tryEnqueue {s : St} (h : Inv s) (aid : ActionId) (tid : TaskId)
    (kind : ActionKind) : Inv (tryEnqueue s aid tid kind) := by
  obtain ⟨hb, ha, ho, hd, hc, hcm, hdt⟩ := h
  unfold tryEnqueue
  by_cases h1 : (s.runStatus != .active) = true
  · simp only [h1, ↓reduceIte]; exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  · simp only [h1]
    have hsact : s.runStatus = .active := by
      cases hst : s.runStatus <;> simp_all
    have hc0 : s.completions = 0 := by
      have hne : s.completions ≠ 1 := fun h1 => by
        have := hcm.mp h1; simp [hsact] at this
      omega
    by_cases h2 : hasAction s.outbox aid = true
    · simp only [h2, ↓reduceIte]; exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · simp only [h2]
      have hnotmem : aid ∉ s.outbox.map (·.actionId) := fun hm =>
        h2 (mem_map_actionId_of_hasAction.mpr hm)
      by_cases h2b : taskHasHeldAction s.outbox tid = true
      · simp only [h2b, ↓reduceIte]; exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      · simp only [h2b]
        by_cases h3 : s.turnsUsed < s.budgetMax
        · simp only [h3, ↓reduceIte]
          cases findTask s.tasks tid with
          | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
          | some t =>
            simp only
            by_cases h4 : (!taskReadyForKind t kind) = true
            · simp only [h4, ↓reduceIte]; exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
            · simp only [h4]
              constructor
              · dsimp; omega
              · exact ha
              · exact List.nodup_cons.mpr ⟨hnotmem, ho⟩
              · exact hd
              · exact hc
              · dsimp; split <;> simp [hc0, hsact]
              · exact hdt
        · simp only [h3, ↓reduceIte]
          exact ⟨hb, ha, ho, hd, hc, by simp [hc0], hdt⟩

private theorem inv_applyPayload {s : St} (h : Inv s) (tid : TaskId) (p : DeliveryPayload) :
    Inv (applyPayload s tid p) := by
  obtain ⟨hb, ha, ho, hd, hc, hcm, hdt⟩ := h
  cases p with
  | workerExited attempt rev reported =>
    refine ⟨hb, ha, ho, hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
    intro t ht; split <;> intro hdone
    · cases hdone
    · exact ht hdone
  | diskVerified rev evidence =>
    refine ⟨hb, ha, ho, hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
    intro t ht; split <;> intro hdone
    · cases hdone
    · exact ht hdone
  | reviewerPass rev =>
    refine ⟨hb, ha, ho, hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
    intro t ht; split <;> intro hdone
    · rename_i hcond
      have hv : t.status = .verified := beq_iff_eq.mp ((Bool.and_eq_true _ _).mp hcond).1
      simp [hv] at hdone
    · exact ht hdone
  | permissionDenied attempt =>
    refine ⟨hb, ha, ho, nodup_addDecision hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
    intro t ht; split <;> intro hdone
    · exact ht hdone
    · cases hdone
  | rateLimited attempt =>
    refine ⟨hb, ha, ho, hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
    intro t ht; split <;> intro hdone
    · cases hdone
    · exact ht hdone

theorem inv_step {s : St} {who : Actor} {e : Ev} (h : Inv s) : Inv (step s who e) := by
  obtain ⟨hb, ha, ho, hd, hc, hcm, hdt⟩ := h
  cases e with
  | scheduleAction ep aid tid kind =>
    simp only [step]
    split
    · exact inv_tryEnqueue ⟨hb, ha, ho, hd, hc, hcm, hdt⟩ aid tid kind
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | dispatchAction ep aid attempt =>
    simp only [step]
    split
    · cases findAction s.outbox aid with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some rec_ =>
        simp only
        split
        · cases rec_.kind with
          | workerTurn =>
            simp only
            split
            · cases findTask s.tasks rec_.taskId with
              | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
              | some t =>
                simp only
                split
                · refine ⟨hb, ha, by simpa [map_actionId_setActionStatus] using ho, hd, hc, hcm,
                    mapTask_preserves_doneThreeParty hdt ?_⟩
                  intro x _ hdone; cases hdone
                · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
            · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
          | reviewerTurn =>
            simp only
            split
            · cases findTask s.tasks rec_.taskId with
              | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
              | some t =>
                simp only
                split
                · exact ⟨hb, ha, by simpa [map_actionId_setActionStatus] using ho, hd, hc, hcm, hdt⟩
                · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
            · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
          | coordinatorTurn =>
            exact ⟨hb, ha, by simpa [map_actionId_setActionStatus] using ho, hd, hc, hcm, hdt⟩
        · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | reconcileAction ep aid outcome costExhausted =>
    simp only [step]
    split
    · cases findAction s.outbox aid with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some rec_ =>
        simp only
        split
        · refine ⟨hb, ha, by simpa [map_actionId_setActionStatus] using ho, hd, hc, ?_, hdt⟩
          dsimp
          by_cases hce : (costExhausted && (s.runStatus == .active)) = true
          · simp only [hce, ↓reduceIte]
            have hsact : s.runStatus = .active := beq_iff_eq.mp ((Bool.and_eq_true _ _).mp hce).2
            have hne : s.completions ≠ 1 := fun h1 => by
              have := hcm.mp h1; simp [hsact] at this
            simp [hne]
          · simp only [hce, Bool.false_eq_true, ↓reduceIte]
            exact hcm
        · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | receiveDelivery ep did tid payload nextAction =>
    simp only [step]
    split
    · split
      · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      · have hpers : Inv { s with processedIds := did :: s.processedIds } :=
          ⟨hb, fun d hd' => List.mem_cons_of_mem did (ha d hd'), ho, hd, hc, hcm, hdt⟩
        have hs1 := inv_applyPayload hpers tid payload
        cases nextAction with
        | none => exact hs1
        | some p => exact inv_tryEnqueue hs1 p.1 tid p.2
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | sendAck ep did =>
    simp only [step]
    split
    · rename_i hg
      split
      · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      · constructor
        · exact hb
        · intro d hd'
          cases List.mem_cons.mp hd' with
          | inl heq => subst heq; exact hg.2.2
          | inr hrest => exact ha d hrest
        · exact ho
        · exact hd
        · exact hc
        · exact hcm
        · exact hdt
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | writeAttempt tid inAllowed newRev =>
    simp only [step]
    split
    · cases s.activeWriter with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some p =>
        simp only
        split <;> exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | checkFailed ep tid escalate =>
    simp only [step]
    split
    · cases findTask s.tasks tid with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some t =>
        simp only
        split
        · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
        · refine ⟨hb, ha, ho, ?_, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
          · dsimp; split
            · exact nodup_addDecision hd
            · exact hd
          · intro x hx; split <;> intro hdone
            · exact hx hdone
            · dsimp at hdone; split at hdone <;> cases hdone
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | reviewChanges ep tid escalate =>
    simp only [step]
    split
    · cases findTask s.tasks tid with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some t =>
        simp only
        split
        · refine ⟨hb, ha, ho, ?_, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
          · dsimp; split
            · exact nodup_addDecision hd
            · exact hd
          · intro x hx; split <;> intro hdone
            · dsimp at hdone; split at hdone <;> cases hdone
            · exact hx hdone
        · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | completeTask ep tid =>
    simp only [step]
    split
    · cases findTask s.tasks tid with
      | none => exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
      | some t =>
        simp only
        split
        · refine ⟨hb, ha, ho, hd, hc, hcm, mapTask_preserves_doneThreeParty hdt ?_⟩
          intro x hx; split <;> intro hdone
          · rename_i hcond
            exact ((Bool.and_eq_true _ _).mp hcond).2
          · exact hx hdone
        · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | completeRun ep =>
    simp only [step]
    split
    · rename_i hg
      have hne : s.completions ≠ 1 := fun h1 => hg.2.2.1 (hcm.mp h1)
      have hc0 : s.completions = 0 := by omega
      constructor
      · exact hb
      · exact ha
      · exact ho
      · exact hd
      · dsimp; omega
      · dsimp; simp [hc0]
      · exact hdt
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | resolveDecision tid approved restoreVerified =>
    simp only [step]
    split
    · refine ⟨hb, ha, ho, nodup_removeDecision hd, hc, hcm,
        mapTask_preserves_doneThreeParty hdt ?_⟩
      intro x hx; split <;> intro hdone
      · dsimp at hdone
        by_cases ha' : (!approved) = true
        · simp [ha'] at hdone
        · simp only [ha', Bool.false_eq_true, ↓reduceIte] at hdone
          split at hdone <;> cases hdone
      · exact hx hdone
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | cancelRun =>
    simp only [step]
    split
    · rename_i hg
      have hne : s.completions ≠ 1 := fun h1 => hg.2 (hcm.mp h1)
      have hc0 : s.completions = 0 := by omega
      exact ⟨hb, ha, ho, hd, hc, by dsimp; simp [hc0], hdt⟩
    · exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | managerRestart =>
    simp only [step]
    split <;> exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | orcaAttach =>
    simp only [step]
    split <;> exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩
  | orcaClose =>
    simp only [step]
    split <;> exact ⟨hb, ha, ho, hd, hc, hcm, hdt⟩

inductive Reachable (taskIds : List TaskId) (budget : Nat) : St → Prop where
  | init : Reachable taskIds budget (St.init taskIds budget)
  | step {s : St} (who : Actor) (e : Ev) :
      Reachable taskIds budget s → Reachable taskIds budget (step s who e)

theorem reachable_inv {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) : Inv s := by
  induction h with
  | init => exact inv_init taskIds budget
  | step _ _ _ ih => exact inv_step ih

/-! ## Safety theorems -/

private def Certified (ts : List TaskRec) : Prop :=
  ∀ t ∈ ts, t.status = .verified → t.verifiedRev.isSome = true

private theorem certified_map {ts : List TaskRec} {tid : TaskId} {f : TaskRec → TaskRec}
    (h : Certified ts)
    (hf : ∀ t, (t.status = .verified → t.verifiedRev.isSome = true) →
      (f t).status = .verified → (f t).verifiedRev.isSome = true) :
    Certified (mapTask ts tid f) := by
  intro t ht
  obtain ⟨x, hx, rfl⟩ := List.mem_map.mp ht
  split
  · exact hf x (h x hx)
  · exact h x hx

private theorem certified_payload {s : St} (h : Certified s.tasks) (tid : TaskId)
    (p : DeliveryPayload) : Certified (applyPayload s tid p).tasks := by
  cases p <;> simp only [applyPayload] <;> apply certified_map h <;>
    intro t ht <;> split <;> first | exact ht | simp [TaskRec.verifiedRev]

private theorem enqueue_tasks (s : St) (a : ActionId) (t : TaskId) (k : ActionKind) :
    (tryEnqueue s a t k).tasks = s.tasks :=
  (tryEnqueue_preserves_epoch_writer_tasks s a t k).2.2

theorem verified_has_certificate {ids : List TaskId} {budget : Nat} {s : St}
    (h : Reachable ids budget s) :
    ∀ t ∈ s.tasks, t.status = .verified → t.verifiedRev.isSome = true := by
  change Certified s.tasks
  induction h with
  | init => simp [Certified, St.init, TaskRec.init]
  | @step s who e _ ih =>
    cases e <;> simp only [step]
    repeat
      any_goals
        first
        | exact ih
        | rw [enqueue_tasks]
        | solve | apply certified_payload; exact ih
        | apply certified_map ih; intro x hx; simp [TaskRec.verifiedRev] at hx ⊢ <;> grind
        | split

/-- Turns never exceed the configured budget in any reachable state. -/
theorem turns_within_budget {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) : s.turnsUsed ≤ s.budgetMax :=
  (reachable_inv h).budget

/-- Every ACKed delivery was persisted in `processedIds` before ACK. -/
theorem ack_implies_persisted {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) {d : DeliveryId} (hd : d ∈ s.ackedIds) :
    d ∈ s.processedIds :=
  (reachable_inv h).ackPersisted d hd

/-- Every scheduled outbox action has a distinct action ID. -/
theorem outbox_ids_unique {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) : (s.outbox.map (·.actionId)).Nodup :=
  (reachable_inv h).outboxUnique

/-- Pending decision requests have at most one open entry per task (consolidated gate). -/
theorem decisions_consolidated {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) : s.decisions.Nodup :=
  (reachable_inv h).decisionsUnique

/-- A run completes at most once across all reachable transitions. -/
theorem completion_at_most_once {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) : s.completions ≤ 1 :=
  (reachable_inv h).completionOnce

/-- Every `.done` task in any reachable state holds matching three-party evidence
(`reportedRev = verifiedRev = passRev`). Rejecting a blocked decision NEVER creates `.done`. -/
theorem done_implies_three_party {taskIds : List TaskId} {budget : Nat} {s : St}
    (h : Reachable taskIds budget s) {t : TaskRec} (ht : t ∈ s.tasks) (hdone : t.status = .done) :
    taskHasThreeParty t = true :=
  (reachable_inv h).doneThreeParty t ht hdone

/-- `completeRun` succeeds only when EVERY task in the run holds matching three-party evidence
and no task was rejected. -/
theorem complete_run_requires_all_three_party {taskIds : List TaskId} {budget : Nat} {s : St}
    (hr : Reachable taskIds budget s) {who : Actor} {ep : Epoch}
    (hch : (step s who (.completeRun ep)).completions ≠ s.completions) :
    ∀ t ∈ s.tasks, t.status = .done ∧ taskHasThreeParty t = true := by
  simp only [step] at hch
  split at hch
  · rename_i hg
    have hall : allTasksDone s.tasks = true := hg.2.2.2.2.2
    unfold allTasksDone at hall
    have hallT := ((Bool.and_eq_true _ _).mp hall).2
    intro t ht
    have hdone : t.status = .done := beq_iff_eq.mp (List.all_eq_true.mp hallT t ht)
    exact ⟨hdone, done_implies_three_party hr ht hdone⟩
  · exact absurd rfl hch

/-- Rejecting a blocked decision never marks the task `.done`, so it cannot complete the run. -/
theorem reject_decision_never_marks_done {s : St} {tid : TaskId} {rv : Bool}
    (h : ∀ t ∈ s.tasks, t.id = tid → t.status = .blockedDecision) :
    ∀ t ∈ (step s .human (.resolveDecision tid false rv)).tasks,
      t.id = tid → t.status ≠ .done := by
  simp only [step]
  split
  · intro t ht hid
    unfold mapTask at ht
    obtain ⟨orig, horig, heq⟩ := List.mem_map.mp ht
    subst heq
    by_cases hoid : orig.id = tid
    · have hst := h orig horig hoid
      have hbt : (orig.id == tid) = true := beq_iff_eq.mpr hoid
      simp [hbt, hst]
    · have hbf : (orig.id == tid) = false := beq_false_of_ne hoid
      simp only [hbf, Bool.false_eq_true, ↓reduceIte] at hid
      exact absurd hid hoid
  · intro t ht hid
    rw [h t ht hid]
    decide

/-- Coordinator lease epoch never decreases. -/
theorem epoch_monotonic (s : St) (who : Actor) (e : Ev) :
    (step s who e).ownerEpoch ≥ s.ownerEpoch := by
  cases e with
  | scheduleAction ep aid tid kind =>
    simp only [step]; split
    · rw [(tryEnqueue_preserves_epoch_writer_tasks s aid tid kind).1]; exact Nat.le_refl _
    · exact Nat.le_refl _
  | receiveDelivery ep did tid payload nextAction =>
    simp only [step]; split
    · split
      · exact Nat.le_refl _
      · have h1 := (applyPayload_preserves_meta { s with processedIds := did :: s.processedIds } tid payload).1
        cases nextAction with
        | none => rw [h1]; exact Nat.le_refl _
        | some p =>
          rw [(tryEnqueue_preserves_epoch_writer_tasks _ p.1 tid p.2).1, h1]
          exact Nat.le_refl _
    · exact Nat.le_refl _
  | dispatchAction ep aid attempt =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => exact Nat.le_refl _
      | some rec_ =>
        simp only; split
        · cases rec_.kind with
          | workerTurn =>
            simp only; split
            · cases findTask s.tasks rec_.taskId with
              | none => exact Nat.le_refl _
              | some t => simp only; split <;> exact Nat.le_refl _
            · exact Nat.le_refl _
          | reviewerTurn =>
            simp only; split
            · cases findTask s.tasks rec_.taskId with
              | none => exact Nat.le_refl _
              | some t => simp only; split <;> exact Nat.le_refl _
            · exact Nat.le_refl _
          | coordinatorTurn => exact Nat.le_refl _
        · exact Nat.le_refl _
    · exact Nat.le_refl _
  | reconcileAction ep aid outcome costExhausted =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => exact Nat.le_refl _
      | some rec_ => simp only; split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | writeAttempt tid inAllowed newRev =>
    simp only [step]; split
    · cases s.activeWriter with
      | none => exact Nat.le_refl _
      | some p => simp only; split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | checkFailed ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact Nat.le_refl _
      | some t => simp only; split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | reviewChanges ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact Nat.le_refl _
      | some t => simp only; split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | completeTask ep tid =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact Nat.le_refl _
      | some t => simp only; split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | managerRestart =>
    simp only [step]; split
    · exact Nat.le_succ _
    · exact Nat.le_refl _
  | sendAck ep did =>
    simp only [step]; split
    · split <;> exact Nat.le_refl _
    · exact Nat.le_refl _
  | completeRun ep =>
    simp only [step]; split <;> exact Nat.le_refl _
  | resolveDecision tid approved rv =>
    simp only [step]; split <;> exact Nat.le_refl _
  | cancelRun =>
    simp only [step]; split <;> exact Nat.le_refl _
  | orcaAttach =>
    simp only [step]; split <;> exact Nat.le_refl _
  | orcaClose =>
    simp only [step]; split <;> exact Nat.le_refl _

/-- Stale-epoch manager actions are completely inert (fencing after restart). -/
theorem stale_epoch_schedule_ignored {s : St} {who : Actor} {ep : Epoch}
    {aid : ActionId} {tid : TaskId} {kind : ActionKind} (hne : ep ≠ s.ownerEpoch) :
    step s who (.scheduleAction ep aid tid kind) = s := by
  simp [step, hne]

theorem stale_epoch_dispatch_ignored {s : St} {who : Actor} {ep : Epoch}
    {aid : ActionId} {attempt : AttemptId} (hne : ep ≠ s.ownerEpoch) :
    step s who (.dispatchAction ep aid attempt) = s := by
  simp [step, hne]

theorem stale_epoch_receive_ignored {s : St} {who : Actor} {ep : Epoch}
    {did : DeliveryId} {tid : TaskId} {p : DeliveryPayload}
    {na : Option (ActionId × ActionKind)} (hne : ep ≠ s.ownerEpoch) :
    step s who (.receiveDelivery ep did tid p na) = s := by
  simp [step, hne]

/-- Redelivering an already persisted delivery ID is completely inert (idempotent receive). -/
theorem delivery_idempotent {s : St} {who : Actor} {ep : Epoch} {did : DeliveryId}
    {tid : TaskId} {p : DeliveryPayload} {na : Option (ActionId × ActionKind)}
    (hmem : did ∈ s.processedIds) :
    step s who (.receiveDelivery ep did tid p na) = s := by
  simp [step, hmem]

/-- ACK cannot be recorded unless the delivery ID is already persisted. -/
theorem ack_requires_persisted {s : St} {who : Actor} {ep : Epoch} {did : DeliveryId}
    (hnot : did ∉ s.processedIds) :
    step s who (.sendAck ep did) = s := by
  simp [step, hnot]

/-- A task with a `dispatchedUnknown` or `reconcileHold` action cannot schedule another turn. -/
theorem held_task_cannot_schedule {s : St} {who : Actor} {ep : Epoch}
    {aid : ActionId} {tid : TaskId} {kind : ActionKind}
    (hheld : taskHasHeldAction s.outbox tid = true) :
    step s who (.scheduleAction ep aid tid kind) = s := by
  simp only [step]
  split
  · unfold tryEnqueue
    by_cases h1 : (s.runStatus != .active) = true
    · simp [h1]
    · simp only [h1]
      by_cases h2 : hasAction s.outbox aid = true
      · simp [h2]
      · simp [h2, hheld]
  · rfl

/-- A cancelled run stays cancelled, schedules no new outbox action, never increases `turnsUsed`,
and never launches a new writer. -/
theorem no_turn_after_cancel {s : St} {who : Actor} {e : Ev}
    (hc : s.runStatus = .cancelled) :
    (step s who e).runStatus = .cancelled ∧
    (step s who e).turnsUsed = s.turnsUsed ∧
    (step s who e).outbox.map (·.actionId) = s.outbox.map (·.actionId) ∧
    (s.activeWriter = none → (step s who e).activeWriter = none) := by
  cases e with
  | scheduleAction ep aid tid kind =>
    simp [step, hc]
  | dispatchAction ep aid attempt =>
    simp [step, hc]
  | reconcileAction ep aid outcome costExhausted =>
    simp only [step]
    split
    · cases findAction s.outbox aid with
      | none => exact ⟨hc, rfl, rfl, id⟩
      | some rec_ =>
        simp only; split
        · exact ⟨by simp [hc], rfl, map_actionId_setActionStatus _ _ _, id⟩
        · exact ⟨hc, rfl, rfl, id⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | receiveDelivery ep did tid payload nextAction =>
    simp only [step]
    split
    · split
      · exact ⟨hc, rfl, rfl, id⟩
      · have hm := applyPayload_preserves_meta { s with processedIds := did :: s.processedIds } tid payload
        let s1 := applyPayload { s with processedIds := did :: s.processedIds } tid payload
        have hs1c : s1.runStatus = .cancelled := by simpa [s1, hc] using hm.2.1
        have htry : ∀ aid k, tryEnqueue s1 aid tid k = s1 := fun aid k => by simp [tryEnqueue, hs1c]
        cases nextAction with
        | none =>
          exact ⟨hs1c, hm.2.2.1, congrArg (List.map (·.actionId)) hm.2.2.2.2.1, hm.2.2.2.2.2⟩
        | some p =>
          change (tryEnqueue s1 p.1 tid p.2).runStatus = .cancelled ∧
            (tryEnqueue s1 p.1 tid p.2).turnsUsed = s.turnsUsed ∧
            (tryEnqueue s1 p.1 tid p.2).outbox.map (·.actionId) = s.outbox.map (·.actionId) ∧
            (s.activeWriter = none → (tryEnqueue s1 p.1 tid p.2).activeWriter = none)
          rw [htry p.1 p.2]
          exact ⟨hs1c, hm.2.2.1, congrArg (List.map (·.actionId)) hm.2.2.2.2.1, hm.2.2.2.2.2⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | sendAck ep did =>
    simp only [step]; split
    · split <;> exact ⟨hc, rfl, rfl, id⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | writeAttempt tid inAllowed newRev =>
    simp [step, hc]
  | checkFailed ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨hc, rfl, rfl, id⟩
      | some t => simp only; split <;> exact ⟨hc, rfl, rfl, id⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | reviewChanges ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨hc, rfl, rfl, id⟩
      | some t => simp only; split <;> exact ⟨hc, rfl, rfl, id⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | completeTask ep tid =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨hc, rfl, rfl, id⟩
      | some t => simp only; split <;> exact ⟨hc, rfl, rfl, id⟩
    · exact ⟨hc, rfl, rfl, id⟩
  | completeRun ep =>
    simp [step, hc]
  | resolveDecision tid approved rv =>
    simp only [step]; split <;> exact ⟨hc, rfl, rfl, id⟩
  | cancelRun =>
    simp only [step]; split <;> exact ⟨by first | rfl | exact hc, rfl, rfl, id⟩
  | managerRestart =>
    simp only [step]; split <;> exact ⟨hc, rfl, rfl, id⟩
  | orcaAttach =>
    simp only [step]; split <;> exact ⟨hc, rfl, rfl, id⟩
  | orcaClose =>
    simp only [step]; split <;> exact ⟨hc, rfl, rfl, id⟩

/-- Once budget is exhausted (`turnsUsed = budgetMax`), no new turn is scheduled and `turnsUsed`
never increases. -/
theorem no_new_turn_at_budget_cap {s : St} {who : Actor} {e : Ev}
    (hb : s.turnsUsed = s.budgetMax) :
    (step s who e).turnsUsed = s.turnsUsed ∧
    (step s who e).outbox.map (·.actionId) = s.outbox.map (·.actionId) := by
  have htry : ∀ s' aid tid k, s'.turnsUsed = s'.budgetMax →
      (tryEnqueue s' aid tid k).turnsUsed = s'.turnsUsed ∧
      (tryEnqueue s' aid tid k).outbox.map (·.actionId) = s'.outbox.map (·.actionId) := by
    intro s' aid tid k hcap
    unfold tryEnqueue
    have hnotlt : ¬ s'.turnsUsed < s'.budgetMax := by omega
    by_cases h1 : (s'.runStatus != .active) = true
    · simp [h1]
    · simp only [h1]
      by_cases h2 : hasAction s'.outbox aid = true
      · simp [h2]
      · simp only [h2]
        by_cases h2b : taskHasHeldAction s'.outbox tid = true
        · simp [h2b]
        · simp [h2b, hnotlt]
  cases e with
  | scheduleAction ep aid tid kind =>
    simp only [step]; split
    · exact htry s aid tid kind hb
    · exact ⟨rfl, rfl⟩
  | dispatchAction ep aid attempt =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => exact ⟨rfl, rfl⟩
      | some rec_ =>
        simp only; split
        · cases rec_.kind with
          | workerTurn =>
            simp only; split
            · cases findTask s.tasks rec_.taskId with
              | none => exact ⟨rfl, rfl⟩
              | some t =>
                simp only; split
                · exact ⟨rfl, map_actionId_setActionStatus _ _ _⟩
                · exact ⟨rfl, rfl⟩
            · exact ⟨rfl, rfl⟩
          | reviewerTurn =>
            simp only; split
            · cases findTask s.tasks rec_.taskId with
              | none => exact ⟨rfl, rfl⟩
              | some t =>
                simp only; split
                · exact ⟨rfl, map_actionId_setActionStatus _ _ _⟩
                · exact ⟨rfl, rfl⟩
            · exact ⟨rfl, rfl⟩
          | coordinatorTurn =>
            exact ⟨rfl, map_actionId_setActionStatus _ _ _⟩
        · exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | reconcileAction ep aid outcome costExhausted =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => exact ⟨rfl, rfl⟩
      | some rec_ =>
        simp only; split
        · exact ⟨rfl, map_actionId_setActionStatus _ _ _⟩
        · exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | receiveDelivery ep did tid payload nextAction =>
    simp only [step]; split
    · split
      · exact ⟨rfl, rfl⟩
      · have hm := applyPayload_preserves_meta { s with processedIds := did :: s.processedIds } tid payload
        let s1 := applyPayload { s with processedIds := did :: s.processedIds } tid payload
        have hcap1 : s1.turnsUsed = s1.budgetMax := by
          change (applyPayload { s with processedIds := did :: s.processedIds } tid payload).turnsUsed =
            (applyPayload { s with processedIds := did :: s.processedIds } tid payload).budgetMax
          rw [hm.2.2.1, hm.2.2.2.1]; exact hb
        cases nextAction with
        | none => exact ⟨hm.2.2.1, congrArg (List.map (·.actionId)) hm.2.2.2.2.1⟩
        | some p =>
          have ht := htry s1 p.1 tid p.2 hcap1
          exact ⟨ht.1.trans hm.2.2.1, ht.2.trans (congrArg (List.map (·.actionId)) hm.2.2.2.2.1)⟩
    · exact ⟨rfl, rfl⟩
  | sendAck ep did =>
    simp only [step]; split
    · split <;> exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | writeAttempt tid inAllowed newRev =>
    simp only [step]; split
    · cases s.activeWriter with
      | none => exact ⟨rfl, rfl⟩
      | some p => simp only; split <;> exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | checkFailed ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨rfl, rfl⟩
      | some t => simp only; split <;> exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | reviewChanges ep tid escalate =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨rfl, rfl⟩
      | some t => simp only; split <;> exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | completeTask ep tid =>
    simp only [step]; split
    · cases findTask s.tasks tid with
      | none => exact ⟨rfl, rfl⟩
      | some t => simp only; split <;> exact ⟨rfl, rfl⟩
    · exact ⟨rfl, rfl⟩
  | completeRun ep =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩
  | resolveDecision tid approved rv =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩
  | cancelRun =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩
  | managerRestart =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩
  | orcaAttach =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩
  | orcaClose =>
    simp only [step]; split <;> exact ⟨rfl, rfl⟩

/-- Single-writer exclusion: while a writer is active, no transition replaces it with another
writer without an explicit exit/clear first. -/
theorem single_writer_no_replace {s : St} {who : Actor} {e : Ev} {w : AttemptId × TaskId}
    (hw : s.activeWriter = some w) :
    (step s who e).activeWriter = some w ∨ (step s who e).activeWriter = none := by
  have hpay : ∀ s' tid p, s'.activeWriter = some w →
      (applyPayload s' tid p).activeWriter = some w ∨ (applyPayload s' tid p).activeWriter = none := by
    intro s' tid p h'
    cases p with
    | workerExited attempt rev reported =>
      simp only [applyPayload, h']
      by_cases hc : (w.1 == attempt && w.2 == tid) = true
      · simp [hc]
      · simp [hc]
    | permissionDenied attempt =>
      simp only [applyPayload, h']
      by_cases hc : (w.1 == attempt && w.2 == tid) = true
      · simp [hc]
      · simp [hc]
    | rateLimited attempt =>
      simp only [applyPayload, h']
      by_cases hc : (w.1 == attempt && w.2 == tid) = true
      · simp [hc]
      · simp [hc]
    | diskVerified rev evidence => exact Or.inl h'
    | reviewerPass rev => exact Or.inl h'
  cases e with
  | scheduleAction ep aid tid kind =>
    simp only [step]; split
    · left; rw [(tryEnqueue_preserves_epoch_writer_tasks s aid tid kind).2.1, hw]
    · left; exact hw
  | dispatchAction ep aid attempt =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => left; exact hw
      | some rec_ =>
        simp only; split
        · cases rec_.kind with
          | workerTurn => simp [hw]
          | reviewerTurn => simp [hw]
          | coordinatorTurn => left; exact hw
        · left; exact hw
    · left; exact hw
  | receiveDelivery ep did tid payload nextAction =>
    simp only [step]; split
    · split
      · left; exact hw
      · have h1 := hpay { s with processedIds := did :: s.processedIds } tid payload hw
        cases nextAction with
        | none => exact h1
        | some p => rw [(tryEnqueue_preserves_epoch_writer_tasks _ p.1 tid p.2).2.1]; exact h1
    · left; exact hw
  | reconcileAction ep aid outcome costExhausted =>
    simp only [step]; split
    · cases findAction s.outbox aid with
      | none => left; exact hw
      | some rec_ => simp only; split <;> exact Or.inl hw
    · left; exact hw
  | sendAck ep did =>
    simp only [step]; split
    · split <;> exact Or.inl hw
    · left; exact hw
  | writeAttempt tid inAllowed newRev =>
    simp only [step]; split
    · simp only [hw]; split
      · exact Or.inl rfl
      · exact Or.inl hw
    · left; exact hw
  | checkFailed ep tid escalate =>
    simp [step, hw]
  | reviewChanges ep tid escalate =>
    simp [step, hw]
  | completeTask ep tid =>
    simp [step, hw]
  | completeRun ep =>
    simp [step, hw]
  | resolveDecision tid approved rv =>
    simp only [step]; split <;> exact Or.inl hw
  | cancelRun =>
    simp only [step]; split <;> exact Or.inl hw
  | managerRestart =>
    simp only [step]; split <;> exact Or.inl hw
  | orcaAttach =>
    simp only [step]; split <;> exact Or.inl hw
  | orcaClose =>
    simp only [step]; split <;> exact Or.inl hw

/-- An outbox action whose outcome is already unknown, held, confirmed, or failed is never
re-dispatched blindly. -/
theorem non_prepared_action_not_redispatched {s : St} {who : Actor} {ep : Epoch}
    {aid : ActionId} {attempt : AttemptId} {rec_ : OutboxRec}
    (hfind : findAction s.outbox aid = some rec_) (hne : rec_.status ≠ .prepared) :
    step s who (.dispatchAction ep aid attempt) = s := by
  simp [step, hfind, hne]

/-- Independent read-only reviewers can never mutate the worktree revision. -/
theorem reviewer_never_writes {s : St} {tid : TaskId} {inAllowed : Bool} {newRev : Rev} :
    step s .reviewer (.writeAttempt tid inAllowed newRev) = s := by
  simp [step]

/-- Out-of-allowed-path writes are always denied and never mutate the worktree revision. -/
theorem out_of_scope_write_denied {s : St} {who : Actor} {tid : TaskId} {newRev : Rev} :
    step s who (.writeAttempt tid false newRev) = s := by
  simp [step]

/-- Blocking one task on a permission decision leaves every other independent task untouched. -/
theorem independent_task_unblocked {s : St} {ep : Epoch} {did : DeliveryId}
    {blockedTid otherTid : TaskId} {attempt : AttemptId} (hne : otherTid ≠ blockedTid) :
    findTask (step s .manager (.receiveDelivery ep did blockedTid (.permissionDenied attempt) none)).tasks otherTid =
    findTask s.tasks otherTid := by
  simp only [step]
  split
  · split
    · rfl
    · simp only [applyPayload]
      exact findTask_mapTask_ne hne (fun t => by split <;> rfl)
  · rfl

/-- Closing Orca never cancels the run or alters tasks, outbox, active writer, budget, or epoch. -/
theorem orca_close_not_cancel (s : St) (who : Actor) :
    (step s who .orcaClose).runStatus = s.runStatus ∧
    (step s who .orcaClose).tasks = s.tasks ∧
    (step s who .orcaClose).outbox = s.outbox ∧
    (step s who .orcaClose).activeWriter = s.activeWriter ∧
    (step s who .orcaClose).turnsUsed = s.turnsUsed ∧
    (step s who .orcaClose).ownerEpoch = s.ownerEpoch := by
  simp only [step]
  split <;> exact ⟨rfl, rfl, rfl, rfl, rfl, rfl⟩

/-! ## Non-vacuity examples -/

def checked (r a : Nat) : Evidence :=
  ⟨r, a, [1, 2], [1, 2], true, 1, 1, true, none, false, false⟩

example : ({ checked 1 100 with executed := 0 }).valid 1 = false := by decide
example : ({ checked 1 100 with observed := [1] }).valid 1 = false := by decide
example : ({ checked 1 100 with
    unchanged := false, approval := some (.worker, 1), reason := true, substitute := true
  }).valid 1 = false := by decide
example : ({ checked 1 100 with
    unchanged := false, approval := some (.human, 1), reason := true, substitute := true
  }).valid 1 = true := by decide

/-- Happy path: start without Orca, worker writes, exits, disk verifies, reviewer passes,
completes once with zero prompts; restart mid-run still converges cleanly. -/
def unattendedHappyTrace : List (Actor × Ev) :=
  [ (.manager, .scheduleAction 1 10 1 .workerTurn),
    (.manager, .dispatchAction 1 10 100),
    (.worker, .writeAttempt 1 true 42),
    (.manager, .managerRestart),
    (.manager, .reconcileAction 2 10 (some true) false),
    (.manager, .receiveDelivery 1 1 1 (.workerExited 100 42 true) none),
    (.manager, .receiveDelivery 2 1 1 (.workerExited 100 42 true) none),
    (.manager, .sendAck 2 1),
    (.manager, .receiveDelivery 2 1 1 (.workerExited 100 42 true) none),
    (.manager, .receiveDelivery 2 2 1 (.diskVerified 42 (checked 42 100)) (some (11, .reviewerTurn))),
    (.manager, .sendAck 2 2),
    (.manager, .dispatchAction 2 11 101),
    (.manager, .reconcileAction 2 11 (some true) false),
    (.manager, .receiveDelivery 2 3 1 (.reviewerPass 42) none),
    (.manager, .sendAck 2 3),
    (.manager, .completeTask 2 1),
    (.manager, .completeRun 2) ]

example : (run (St.init [1] 4) unattendedHappyTrace).completions = 1 := by decide
example : (run (St.init [1] 4) unattendedHappyTrace).runStatus = .completed := by decide

/-- Rejecting a blocked task transitions it to `.rejected` and prevents `completeRun` from
completing the run (R1-01). -/
example :
    let final := run (St.init [1] 4)
      [ (.manager, .scheduleAction 1 10 1 .workerTurn),
        (.manager, .dispatchAction 1 10 100),
        (.manager, .reconcileAction 1 10 (some true) false),
        (.manager, .receiveDelivery 1 1 1 (.permissionDenied 100) none),
        (.human, .resolveDecision 1 false false),
        (.manager, .completeRun 1) ]
    (findTask final.tasks 1).map (·.status) = some .rejected ∧
    final.completions = 0 ∧
    final.runStatus = .active := by decide

/-- Crash after send leaves action in `reconcileHold`, blocking BOTH blind re-dispatch AND
scheduling a second turn for that held task (R1-05). -/
example :
    let s := run (St.init [1] 4)
      [ (.manager, .scheduleAction 1 10 1 .workerTurn),
        (.manager, .dispatchAction 1 10 100),
        (.manager, .managerRestart),
        (.manager, .reconcileAction 2 10 none false),
        (.manager, .dispatchAction 2 10 101),
        (.manager, .scheduleAction 2 11 1 .workerTurn) ]
    (findAction s.outbox 10).map (·.status) = some .reconcileHold ∧
    hasAction s.outbox 11 = false := by decide

/-- Review changes requested -> repair -> re-verify -> PASS converges cleanly (R1-07). -/
example :
    let s := run (St.init [1] 6)
      [ (.manager, .scheduleAction 1 10 1 .workerTurn),
        (.manager, .dispatchAction 1 10 100),
        (.manager, .reconcileAction 1 10 (some true) false),
        (.manager, .receiveDelivery 1 1 1 (.workerExited 100 1 true) none),
        (.manager, .receiveDelivery 1 2 1 (.diskVerified 1 (checked 1 100)) (some (11, .reviewerTurn))),
        (.manager, .dispatchAction 1 11 101),
        (.manager, .reconcileAction 1 11 (some true) false),
        (.manager, .reviewChanges 1 1 false),
        (.manager, .scheduleAction 1 12 1 .workerTurn),
        (.manager, .dispatchAction 1 12 102),
        (.manager, .reconcileAction 1 12 (some true) false),
        (.manager, .receiveDelivery 1 3 1 (.workerExited 102 2 true) none),
        (.manager, .receiveDelivery 1 4 1 (.diskVerified 2 (checked 2 102)) (some (13, .reviewerTurn))),
        (.manager, .dispatchAction 1 13 103),
        (.manager, .reconcileAction 1 13 (some true) false),
        (.manager, .receiveDelivery 1 5 1 (.reviewerPass 2) none),
        (.manager, .completeTask 1 1),
        (.manager, .completeRun 1) ]
    s.completions = 1 ∧ s.runStatus = .completed := by decide

/-- Archive only an authenticated, audited, exited writer. The held send is not settled. -/
def archiveExit (s : St) (a t r : Nat) (bound audited exited : Bool) : St :=
  if s.runStatus = .cancelled ∧ s.activeWriter = some (a, t) ∧
      bound = true ∧ audited = true ∧ exited = true then
    applyPayload s t (.workerExited a r false)
  else s

theorem archive_preserves_hold (s : St) (a t r : Nat) (b d e : Bool) :
    let next := archiveExit s a t r b d e
    next.runStatus = s.runStatus ∧ next.turnsUsed = s.turnsUsed ∧
    next.budgetMax = s.budgetMax ∧ next.outbox = s.outbox ∧
    (next.activeWriter ≠ s.activeWriter →
      s.runStatus = .cancelled ∧ b = true ∧ d = true ∧ e = true ∧ next.activeWriter = none) := by
  simp only [archiveExit]
  split
  · rename_i h
    simp [applyPayload, h.1, h.2.1, h.2.2.1, h.2.2.2.1, h.2.2.2.2]
  · simp

example : (archiveExit (run (St.init [1] 2)
    [(.manager, .scheduleAction 1 10 1 .workerTurn), (.manager, .dispatchAction 1 10 100),
     (.manager, .reconcileAction 1 10 none false), (.human, .cancelRun)])
    100 1 42 true true true).activeWriter = none := by decide

end Chaldea.Runtime
