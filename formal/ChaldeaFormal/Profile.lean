namespace Chaldea.Runtime.Profile

-- Command identities include argv, execution minima and named tests. Only the
-- host can establish external ownership and approve a profile for a revision.
structure Approval where
  external : Bool
  approved : Bool
  worktree : Nat
  revision : Nat
  checks : List Nat

structure Checkout where
  worktree : Nat
  revision : Nat
  proposed : List Nat
  claimedApproval : Bool

-- A mismatch denies the whole contract; the checkout never chooses a subset.
def admitted (a : Approval) (c : Checkout) : Bool :=
  a.external && a.approved && a.worktree == c.worktree && a.revision == c.revision &&
    !a.checks.isEmpty

def commands (a : Approval) (c : Checkout) : List Nat :=
  if admitted a c then a.checks else []

theorem launch_requires_approval (a : Approval) (c : Checkout) (id : Nat)
    (h : id ∈ commands a c) :
    a.external = true ∧ a.approved = true ∧ a.worktree = c.worktree ∧
    a.revision = c.revision ∧ id ∈ a.checks := by
  unfold commands at h
  split at h
  · rename_i ok
    simp only [admitted, Bool.and_eq_true, beq_iff_eq, and_assoc] at ok
    exact ⟨ok.1, ok.2.1, ok.2.2.1, ok.2.2.2.1, h⟩
  · simp at h

theorem checkout_cannot_change_commands (a : Approval) (c : Checkout)
    (p : List Nat) (b : Bool) :
    commands a { c with proposed := p, claimedApproval := b } = commands a c := rfl

-- Baseline includes the stable disk/diff gate; observed includes current,
-- check-bound artifacts. No empty contract or omitted requirement can pass.
def passes (a : Approval) (c : Checkout) (baseline : Bool) (observed : Nat → Bool) : Bool :=
  baseline && admitted a c && (commands a c).all observed

theorem no_lower_baseline (a : Approval) (c : Checkout) (b : Bool) (f : Nat → Bool)
    (h : passes a c b f = true) :
    b = true ∧ admitted a c = true ∧ ∀ id ∈ a.checks, f id = true := by
  simp only [passes, Bool.and_eq_true, and_assoc] at h
  exact ⟨h.1, h.2.1, by simpa only [commands, h.2.1, ite_true, List.all_eq_true] using h.2.2⟩

private def trusted : Approval := ⟨true, true, 7, 42, [1, 2]⟩
private def edited : Checkout := ⟨7, 42, [1, 3], true⟩
example : passes trusted edited true (fun _ => true) = true := by decide
example : commands { trusted with external := false } edited = [] := by decide
example : commands trusted { edited with revision := 43 } = [] := by decide

-- Mutant: accept a self-approved checkout list. It adds 3 and drops failing 2.
private def mutant (a : Approval) (c : Checkout) : List Nat :=
  if c.claimedApproval then c.proposed else commands a c

example : 3 ∈ mutant trusted edited ∧ 3 ∉ commands trusted edited ∧
    (mutant trusted edited).all (· != 2) = true ∧
    passes trusted edited true (· != 2) = false := by decide

-- Each exception identifies one rule, path, line number and source digest.
structure Site where
  rule : Nat
  path : Nat
  line : Nat
  digest : Nat
  deriving DecidableEq

def exceptionApplies (trusted reason : Bool) (approved actual : Site) : Bool :=
  trusted && reason && approved == actual

theorem exception_is_local {trusted reason : Bool} {approved actual : Site}
    (h : exceptionApplies trusted reason approved actual = true) :
    trusted = true ∧ reason = true ∧ approved = actual := by
  simpa [exceptionApplies, and_assoc] using h

example : exceptionApplies true true ⟨1,2,3,4⟩ ⟨1,2,3,4⟩ = true := by decide
example : exceptionApplies true true ⟨1,2,3,4⟩ ⟨1,5,3,4⟩ = false := by decide


/-- Missing evidence cannot certify a check or erase an independently observed defect. -/
inductive Receipt where
  | fail | blocked | pass
  deriving DecidableEq

def verdict (a b : Receipt) : Receipt :=
  match a, b with
  | .fail, _ | _, .fail => .fail
  | .blocked, _ | _, .blocked => .blocked
  | _, _ => .pass

theorem evidence_complete (a b : Receipt) :
    verdict a b = .pass ↔ a = .pass ∧ b = .pass := by
  cases a <;> cases b <;> decide

theorem failure_preserved (a : Receipt) :
    verdict a .fail = .fail ∧ verdict .fail a = .fail := by
  cases a <;> decide

example : verdict .pass .pass = .pass := by decide
example : verdict .fail .blocked = .fail := by decide
example : verdict .blocked .pass = .blocked := by decide
example : verdict .blocked (verdict .blocked .fail) = .fail := by decide

-- The pilot admits the next action only on a continuously clear trace.
def observed (events : List Receipt) : Receipt :=
  events.foldl verdict .pass

theorem stop_after_steal (earlier later : List Receipt) :
    observed (earlier ++ .fail :: later) = .fail := by
  have sticky (xs : List Receipt) : xs.foldl verdict .fail = .fail := by
    induction xs with
    | nil => rfl
    | cons x xs ih => exact ih
  simp only [observed, List.foldl_append, List.foldl_cons,
    (failure_preserved _).1, sticky]

example : observed [.pass, .fail, .pass] = .fail := by decide
example : observed [.pass, .pass] = .pass := by decide

end Chaldea.Runtime.Profile
