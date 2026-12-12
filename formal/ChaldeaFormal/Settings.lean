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

-- A revision covers every contributing scope, not only the selected file.
structure View where
  personal : Nat
  project : Nat
  session : Nat
  host : Nat
  deriving DecidableEq

structure Request where
  authorized : Bool
  reviewer : Bool
  confirmed : Bool
  trusted : Bool
  safe : Bool
  coordinated : Bool
  expected : View
  next : View

def save (r : Request) (current : View) : View :=
  if r.authorized ∧ ¬r.reviewer ∧ r.confirmed ∧ r.trusted ∧ r.safe ∧
      r.coordinated ∧ r.expected = current
    then r.next else current

theorem changed_only_if (r : Request) (current : View) (h : save r current ≠ current) :
    r.authorized ∧ ¬r.reviewer ∧ r.confirmed ∧ r.trusted ∧ r.safe ∧
      r.coordinated ∧ r.expected = current := by
  unfold save at h
  split at h
  · assumption
  · contradiction

theorem stale_after_write (a b : Request) (current : View)
    (same : b.expected = current) (changed : save a current ≠ current) :
    save b (save a current) = save a current := by
  apply Classical.byContradiction
  intro h
  exact changed ((changed_only_if b _ h).2.2.2.2.2.2.symm.trans same)

theorem uncoordinated_refused (r : Request) (v : View) (h : r.coordinated = false) :
    save r v = v := by simp [save, h]

private def initial : View := ⟨1, 1, 0, 0⟩
private def resetProject : Request :=
  ⟨true, false, true, true, true, true, initial, {initial with project := 0}⟩

example : (save resetProject initial).project = 0 := by decide
example : (save resetProject {initial with personal := 0}).project = 1 := by decide
example : resolve none (some .supervised) (some .auto) true = .supervised := by decide

-- A read either holds a shared lock or observes no writer marker. The first
-- writer must publish a permanent marker before changing an unlocked layer.
structure ReadFence where
  shared : Bool
  appeared : Bool
  writes : Nat
  excluded : shared = true → writes = 0
  announced : shared = false → writes ≠ 0 → appeared = true

theorem accepted_read_is_stable (f : ReadFence) (ok : f.appeared = false) :
    f.writes = 0 := by
  cases h : f.shared with
  | true => exact f.excluded h
  | false =>
    apply Classical.byContradiction
    intro changed
    exact Bool.false_ne_true (ok.symm.trans (f.announced h changed))

example : ReadFence := ⟨false, true, 2, by simp, by simp⟩

end Chaldea.Settings
