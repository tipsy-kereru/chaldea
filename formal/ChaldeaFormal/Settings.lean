namespace Chaldea.Settings

inductive Mode where
  | off | manual | auto | supervised
  deriving DecidableEq

def resolve (session project personal : Option Mode) (trusted : Bool) : Mode :=
  session.getD ((if trusted then project else none).getD (personal.getD .auto))

theorem explicit_off (p g : Option Mode) (t : Bool) :
    resolve (some .off) p g t = .off := rfl

theorem reset_inherits (p : Mode) (g : Option Mode) :
    resolve none (some p) g true = p := rfl

theorem untrusted_ignored (s p g : Option Mode) :
    resolve s p g false = resolve s none g false := rfl

theorem bounds (host project rounds floor requested : Nat) :
    min host project ≤ host ∧ min host project ≤ project ∧ min 3 rounds ≤ 3 ∧
    floor ≤ max floor requested ∧ requested ≤ max floor requested := by omega

structure Request where
  authorized : Bool
  reviewer : Bool
  confirmed : Bool
  trusted : Bool
  safe : Bool
  expected : Nat
  next : Nat

def save (r : Request) (current : Nat) : Nat :=
  if r.authorized ∧ ¬r.reviewer ∧ r.confirmed ∧ r.trusted ∧ r.safe ∧ r.expected = current
    then r.next else current

theorem changed_only_if (r : Request) (current : Nat) (h : save r current ≠ current) :
    r.authorized ∧ ¬r.reviewer ∧ r.confirmed ∧ r.trusted ∧ r.safe ∧ r.expected = current := by
  unfold save at h
  split at h
  · assumption
  · contradiction

theorem stale_after_write (a b : Request) (current : Nat)
    (same : b.expected = current) (changed : save a current ≠ current) :
    save b (save a current) = save a current := by
  apply Classical.byContradiction
  intro h
  exact changed ((changed_only_if b _ h).2.2.2.2.2.symm.trans same)

example : save ⟨true, false, true, true, true, 1, 2⟩ 1 = 2 := by decide
example : resolve none (some .supervised) (some .auto) true = .supervised := by decide

end Chaldea.Settings
