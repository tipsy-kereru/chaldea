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

end Chaldea.Watch
