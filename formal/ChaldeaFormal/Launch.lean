import ChaldeaFormal.Runtime

namespace Chaldea.Runtime.Launch

-- Refine dispatchAction: a reservation alone is not permission to spawn or send.
inductive Phase where
  | reserved | spawnIntent | started | sendIntent | sent | failed
  deriving DecidableEq

def advance (owner caller : Nat) (stopped : Bool) (p : Phase) : Phase :=
  if stopped || owner != caller then p else
    match p with
    | .reserved => .spawnIntent
    | .spawnIntent => .started
    | .started => .sendIntent
    | .sendIntent => .sent
    | other => other

theorem stopped_fenced (owner caller : Nat) (p : Phase) :
    advance owner caller true p = p := by simp [advance]

theorem stale_fenced (owner caller : Nat) (p : Phase) (h : owner ≠ caller) :
    advance owner caller false p = p := by simp [advance, h]

-- One transaction records the failure, releases the slot and opens the decision.
def recover (p : Phase) : Phase × Bool × Bool :=
  if p = .reserved then (.failed, false, true) else (p, true, false)

theorem release_only_reserved (p : Phase) (h : (recover p).2.1 = false) :
    p = .reserved ∧ recover p = (.failed, false, true) := by
  cases p <;> simp_all [recover]

example : recover .spawnIntent = (.spawnIntent, true, false) := by decide
example : recover .sendIntent = (.sendIntent, true, false) := by decide
example : let go := advance 1 1 false; go (go (go (go .reserved))) = .sent := by decide

-- A missing prompt is not proof that native process startup was read-only.
def startupDecision (exited audited unchanged : Bool) : Option Bool :=
  if exited && audited then some (!unchanged) else none

theorem startup_release_requires_audit (e a u violation : Bool)
    (h : startupDecision e a u = some violation) :
    e = true ∧ a = true ∧ violation = !u := by
  cases e <;> cases a <;> simp_all [startupDecision]

example : startupDecision true true false = some true := by decide

-- Only a complete write may supply verdict evidence. Zero bytes return to
-- startup audit, while a prefix keeps the uncertain send intent.
def delivery (written required : Nat) : Phase :=
  if written = 0 then .started else if written = required then .sent else .sendIntent

theorem verdict_requires_complete (n total : Nat) (h : delivery n total = .sent) :
    n ≠ 0 ∧ n = total := by
  unfold delivery at h
  split at h <;> simp_all

example : delivery 0 100 = .started := by decide
example : delivery 1 100 = .sendIntent := by decide
example : delivery 100 100 = .sent := by decide

-- Discovery is read-only. Matching host evidence cannot promote an unapproved
-- or managed request, nor can a resume request seed a second run.
inductive Handoff where
  | inspect | execute | resume
  deriving DecidableEq

def mayDispatch (request : Handoff) (approved managed matched bounded existing : Bool) : Bool :=
  approved && !managed && matched && bounded &&
    match request with
    | .inspect => false
    | .execute => true
    | .resume => existing

theorem handoff_requires_authority (r : Handoff) (a m h b e : Bool)
    (ok : mayDispatch r a m h b e = true) :
    a = true ∧ m = false ∧ h = true ∧ b = true ∧ r ≠ .inspect := by
  cases r <;> cases a <;> cases m <;> cases h <;> cases b <;> simp_all [mayDispatch]

theorem recovery_never_seeds (a m h b : Bool) :
    mayDispatch .resume a m h b false = false := by simp [mayDispatch]

example : mayDispatch .execute true false true true false = true := by decide
example : mayDispatch .resume true false true true true = true := by decide
example : mayDispatch .execute true false false true false = false := by decide

-- Native controls can narrow a worker's scope, never authorize a review write.
-- The audit is mandatory even when the harness accepted a path rule.
inductive WritePolicy where
  | readOnly | pathRules | postAudit
  deriving DecidableEq

def writePolicy (worker nonempty native representable : Bool) : Option WritePolicy :=
  if !(worker && nonempty) then some .readOnly
  else if native then (if representable then some .pathRules else none)
  else some .postAudit

theorem no_review_writes (s n r : Bool) :
    writePolicy false s n r = some .readOnly := by simp [writePolicy]

theorem empty_scope_readonly (w n r : Bool) :
    writePolicy w false n r = some .readOnly := by simp [writePolicy]

theorem no_silent_downgrade (w s r : Bool) :
    writePolicy w s true r ≠ some .postAudit := by
  cases w <;> cases s <;> cases r <;> decide

example : writePolicy true true true false = none := by decide
example : writePolicy true true true true = some .pathRules := by decide
example : writePolicy true true false false = some .postAudit := by decide

end Chaldea.Runtime.Launch
