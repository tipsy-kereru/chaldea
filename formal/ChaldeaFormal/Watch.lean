namespace Chaldea.Watch

/-- Only the amendment worker receives current, unresolved review evidence. -/
def forward (worker openFinding : Bool) (candidate discovery : Nat) : Bool :=
  worker && openFinding && candidate == discovery

theorem forward_safe {w f : Bool} {c d : Nat} (h : forward w f c d) :
    w = true ∧ f = true ∧ c = d := by
  simpa [forward, and_assoc] using h

example : forward true true 2 2 = true := by decide
example : forward false true 2 2 = false := by decide
example : forward true true 3 2 = false := by decide

def admit (live owner : Bool) (now deadline used cap : Nat) : Bool :=
  live && owner && decide (now < deadline) && decide (used < cap)

theorem admit_safe {live owner : Bool} {t d u c : Nat} (h : admit live owner t d u c) :
    live = true ∧ owner = true ∧ t < d ∧ u < c := by
  simpa [admit, and_assoc] using h

example : admit true true 9 10 3 4 = true := by decide
example : admit true true 10 10 3 4 = false := by decide
example : admit true false 9 10 3 4 = false := by decide

def ready (approved held : Bool) (now due : Nat) : Bool :=
  approved && !held && decide (due ≤ now)

theorem ready_safe {a h : Bool} {t d : Nat} (p : ready a h t d) :
    a = true ∧ h = false ∧ d ≤ t := by
  simpa [ready, and_assoc] using p

example : ready true false 4 4 = true := by decide
example : ready true true 5 4 = false := by decide
example : ready false false 6 4 = false := by decide

inductive Tool where
  | read | grep | glob | edit | write | shell | delegate
  deriving DecidableEq

def tools (worker : Bool) : List Tool :=
  [.read, .grep, .glob] ++ (if worker then [.edit, .write] else [])

theorem reviewer_read_only {tool : Tool} (h : tool ∈ tools false) :
    tool = .read ∨ tool = .grep ∨ tool = .glob := by
  simpa [tools] using h

example : Tool.edit ∈ tools true := by decide
example : Tool.shell ∉ tools true := by decide

def escalate (same total : Nat) : Bool := decide (3 ≤ same ∨ 5 ≤ total)

theorem retry_bounded {same total : Nat} (p : escalate same total = false) :
    same < 3 ∧ total < 5 := by
  simp [escalate] at p
  omega

example : escalate 3 3 = true := by decide
example : escalate 1 5 = true := by decide
example : escalate 2 4 = false := by decide

/-- Neither a confirmed send nor a matching revision proves which turn succeeded. -/
def acceptReport (run action attempt revision : Bool) : Bool :=
  run && action && attempt && revision

theorem report_bound {r a t v : Bool} (p : acceptReport r a t v) :
    r = true ∧ a = true ∧ t = true ∧ v = true := by
  simpa [acceptReport, and_assoc] using p

example : acceptReport false true true true = false := by decide
example : acceptReport true false true true = false := by decide

/-- Approving a disk violation cannot clear an independent quota stop. -/
def retryAfterAudit (approved quota fallback reset : Bool) : Bool :=
  approved && (!quota || fallback || reset)

theorem quota_still_blocks (approved : Bool) :
    retryAfterAudit approved true false false = false := by
  simp [retryAfterAudit]

example : retryAfterAudit true true true false = true := by decide

/-- Resolution consumes only the displayed decision, even when a successor is already open. -/
def resolve (current requested : Nat) (next : Option Nat) : Option Nat :=
  if current == requested then next else some current

theorem replay_keeps_successor {old next : Nat} (fresh : old ≠ next) (later : Option Nat) :
    resolve next old later = some next := by
  simp [resolve, Ne.symm fresh]

example : resolve 4 4 (some 5) = some 5 := by decide
example : resolve 5 4 none = some 5 := by decide

/-- Unknown or exhausted legacy bindings need confirmation; never silently reset to primary. -/
def resumeFallback (armed primary distinct confirmed : Bool) : Bool :=
  armed && ((primary && distinct) || confirmed)

theorem fallback_needs_evidence {a p d c : Bool} (h : resumeFallback a p d c) :
    a = true ∧ ((p = true ∧ d = true) ∨ c = true) := by
  simpa [resumeFallback] using h

example : resumeFallback true true true false = true := by decide
example : resumeFallback true false true false = false := by decide

/-- A recovered worker's missing result remains a separate stop after a path decision. -/
def resultHold (confirmed recovering matched : Bool) : Bool :=
  confirmed && recovering && !matched

theorem path_approval_cannot_supply_report :
    resolve 4 4 (if resultHold true true false then some 5 else none) = some 5 := by decide

example : resultHold true true true = false := by decide

/-- The coordinator hands off an approved execution only. A boot job can never seed a run. -/
inductive Entry where
  | deny | start | attach | resume | stopped
  deriving DecidableEq

def enter (execute topLevel approved recovery known same stopped locked : Bool) : Entry :=
  if !(execute && topLevel && approved) then .deny
  else if !known then if recovery then .deny else .start
  else if !same then .deny
  else if stopped then .stopped
  else if locked then .attach else .resume

theorem no_child_dispatch (e a r x s t l : Bool) :
    enter e false a r x s t l = .deny := by simp [enter]

theorem recovery_never_starts (e c a x s t l : Bool) :
    enter e c a true x s t l ≠ .start := by
  unfold enter
  repeat' split
  all_goals first | contradiction | decide

theorem single_manager (e c a r s t : Bool) :
    enter e c a r true s t true ≠ .resume := by
  unfold enter
  repeat' split
  all_goals first | contradiction | decide

theorem same_approval_required (e c a r t l : Bool) :
    enter e c a r true false t l = .deny := by simp [enter]

example : enter true true true false false false false false = .start := by decide
example : enter true true true true true true false false = .resume := by decide
example : enter true true true false true true false true = .attach := by decide
example : enter false true true false false false false false = .deny := by decide

def approvedTree (sameRepo sameHead clean priorWorker : Bool) : Bool :=
  sameRepo && sameHead && (clean || priorWorker)

theorem firstLaunch_clean {repo head clean : Bool} (h : approvedTree repo head clean false) :
    repo = true ∧ head = true ∧ clean = true := by simpa [approvedTree, and_assoc] using h

theorem replacement_denied (head clean prior : Bool) :
    approvedTree false head clean prior = false := by simp [approvedTree]

theorem workerCannotAuthorizeNewHead (repo clean prior : Bool) :
    approvedTree repo false clean prior = false := by simp [approvedTree]

theorem stopped_never_dispatches (locked : Bool) :
    enter true true true true true true true locked = .stopped := by simp [enter]

/-- An explicit runtime target is not permission to replace an unowned binary. -/
def installRuntime (selected sourceMatches absent owned unchanged upgrade : Bool) : Bool :=
  selected && sourceMatches && (absent || (owned && unchanged && upgrade))

theorem replacement_owned {s m o u v : Bool} (h : installRuntime s m false o u v) :
    s = true ∧ m = true ∧ o = true ∧ u = true ∧ v = true := by
  simpa [installRuntime, and_assoc] using h

example : installRuntime true true true false false false = true := by decide
example : installRuntime true true false true false true = false := by decide
example : installRuntime true true false true true false = false := by decide

inductive Leaf where
  | implement | debug | refactor | review
  deriving DecidableEq

def selectLeaf (review failed fix structural : Bool) : Leaf :=
  if review then .review else if failed || fix then .debug
  else if structural then .refactor else .implement

theorem reviewer_isolated (f x s : Bool) : selectLeaf true f x s = .review := by
  rfl

theorem worker_no_verdict (f x s : Bool) : selectLeaf false f x s ≠ .review := by
  unfold selectLeaf
  repeat' split
  all_goals first | contradiction | decide

example : selectLeaf false true false true = .debug := by decide
example : selectLeaf false false false true = .refactor := by decide

def readyRank (verification repairing : Bool) : Nat :=
  if verification then 0 else if repairing then 1 else 2

theorem pending_before_edits (a b : Bool) : readyRank true a < readyRank false b := by
  cases b <;> decide +revert

example : readyRank false true < readyRank false false := by decide
example : readyRank true false = readyRank true true := by decide
def metricTurn (review approved lastGate regressionPassed : Bool) (exitCode : Nat) : Bool :=
  !review && approved && lastGate && regressionPassed && (exitCode == 42)

theorem metric_authority {r a l p : Bool} {n : Nat} (h : metricTurn r a l p n) :
    r = false ∧ a = true ∧ l = true ∧ p = true ∧ n = 42 := by
  simpa [metricTurn, and_assoc] using h

example : metricTurn false true true true 42 = true := by decide
example : metricTurn false false true true 42 = false := by decide
example : metricTurn true true true true 42 = false := by decide
def freshMetric (proven current : Bool) : Bool := proven && current

theorem changed_requires_revalidation (proven : Bool) : freshMetric proven false = false := by
  simp [freshMetric]

example : freshMetric true true = true := by decide
inductive Sources where
  | ai | graph | both | off
  deriving DecidableEq

def recallFor (mode : Sources) (isGraph reviewer approved focused need : Bool) : Bool :=
  !reviewer && approved && (!focused || need) &&
    decide (mode = .both ∨ mode = (if isGraph then .graph else .ai))

theorem recall_no_authority (m : Sources) (g r f n : Bool) :
    recallFor m g r false f n = false := by simp [recallFor]

theorem recall_no_review (m : Sources) (g a f n : Bool) :
    recallFor m g true a f n = false := by simp [recallFor]

theorem recall_disabled (g r a f n : Bool) : recallFor .off g r a f n = false := by
  cases g <;> simp [recallFor]

example : recallFor .both true false true true true = true := by decide
example : recallFor .ai true false true false true = false := by decide
end Chaldea.Watch
