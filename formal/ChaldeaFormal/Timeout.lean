namespace Chaldea.Runtime.Timeout

-- An extension retains the original attempt and the original absolute cap.
structure Window where
  attempt : Nat
  expires : Nat
  cap : Nat
  deriving DecidableEq

def extend (w : Window) (now interval : Nat) (live progress authorized : Bool) : Option Window :=
  if live ∧ progress ∧ authorized ∧ now < w.cap ∧ 0 < interval then
    some { w with expires := min (now + interval) w.cap }
  else none

theorem bounded (w w' : Window) (now interval : Nat) (l p a : Bool)
    (h : extend w now interval l p a = some w') :
    l ∧ p ∧ a ∧ w'.attempt = w.attempt ∧ w'.cap = w.cap ∧ now < w'.expires ∧ w'.expires ≤ w.cap := by
  unfold extend at h
  split at h
  · rename_i ok
    cases h
    exact ⟨ok.1, ok.2.1, ok.2.2.1, rfl, rfl, by dsimp; omega, Nat.min_le_right _ _⟩
  · contradiction

-- A checkpoint is not a worker report. Uncertain delivery or exit remains held.
def checkpoint (delivered exited stable inScope : Bool) (rev : Nat) : Option Nat :=
  if delivered ∧ exited ∧ stable ∧ inScope then some rev else none

def resume (saved : Option Nat) (current : Nat) (approved budget : Bool) : Bool :=
  approved && budget && saved == some current

theorem resume_requires_evidence (d e s p a b : Bool) (old current : Nat)
    (h : resume (checkpoint d e s p old) current a b = true) :
    d ∧ e ∧ s ∧ p ∧ a ∧ b ∧ old = current := by
  simp only [resume, Bool.and_eq_true, beq_iff_eq, checkpoint] at h
  split at h
  · rename_i ok
    exact ⟨ok.1, ok.2.1, ok.2.2.1, ok.2.2.2, h.1.1, h.1.2, Option.some.inj h.2⟩
  · cases h.2

example : extend ⟨1, 5, 8⟩ 5 5 true true true = some ⟨1, 8, 8⟩ := by decide
example : extend ⟨1, 8, 8⟩ 8 5 true true true = none := by decide
example : resume (checkpoint true true true true 9) 9 true true = true := by decide
example : resume (checkpoint true false true true 9) 9 true true = false := by decide
example : resume (checkpoint true true true true 9) 10 true true = false := by decide

end Chaldea.Runtime.Timeout
