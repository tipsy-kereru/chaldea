/- Installation protocol: abstract file identities include type, bytes and relevant metadata.
   A move represents a single OS no-replace operation, not a check followed by rename. -/
namespace Chaldea.Install

structure Locks where
  project : Bool
  legacyProject : Bool
  skills : Bool
  legacySkills : Bool

def held (l : Locks) (stateOnly : Bool) : Bool :=
  l.project && l.legacyProject && (stateOnly || (l.skills && l.legacySkills))

abbrev File := Option Nat

def replace (l : Locks) (check : Bool) (snapshot current next : File) : File :=
  if !check && held l false && current == snapshot then next else current

theorem check_read_only (l : Locks) (s c n : File) : replace l true s c n = c := by
  simp [replace]

theorem shared_write_fenced (l : Locks) (s c n : File) (h : held l false = false) :
    replace l false s c n = c := by simp [replace, h]

-- Reversing the expected and desired values models rollback of one written entry.
theorem preserve_concurrent_edit (l : Locks) (old written current : File) (h : current ≠ written) :
    replace l false written current old = current := by
  simp [replace, show (current == written) = false from beq_eq_false_iff_ne.mpr h]

def move (l : Locks) (check stateOnly : Bool) (snapshot : Nat) (backup source dest : File) : File × File :=
  if !check && held l stateOnly && backup == some snapshot && source == some snapshot && dest == none
  then (none, source) else (source, dest)

theorem move_never_overwrites (l : Locks) (check stateOnly : Bool) (s d : Nat) (b c : File) :
    move l check stateOnly s b c (some d) = (c, some d) := by simp [move]

theorem migration_needs_backup (l : Locks) (stateOnly : Bool) (s : Nat) (c d : File) :
    move l false stateOnly s none c d = (c, d) := by simp [move]

theorem migration_check_read_only (l : Locks) (stateOnly : Bool) (s : Nat) (b c d : File) :
    move l true stateOnly s b c d = (c, d) := by simp [move]

example : move ⟨true, true, false, false⟩ false true 1 (some 1) (some 1) none =
    (none, some 1) := by decide
example : replace ⟨true, true, true, true⟩ false (some 1) (some 1) (some 2) = some 2 := by decide

-- The actual moved file, not an earlier read, becomes the exclusive backup.
def retire (l : Locks) (check owned : Bool) (digest : Nat) (backup current : File) : File :=
  if owned && backup == current then replace l check (some digest) current none else current

theorem retire_only_owned (l : Locks) (check owned : Bool) (digest bytes : Nat) (b : File)
    (h : retire l check owned digest b (some bytes) = none) :
    owned = true ∧ check = false ∧ b = some digest ∧ bytes = digest := by
  simp [retire, replace] at h
  grind

example : retire ⟨true, true, true, true⟩ false true 1 (some 1) (some 1) = none := by decide

-- A relative no-replace move uses one pinned parent for both names.
def pinnedMove (parent fromDir toDir : Nat) (clean : Bool) : Bool :=
  clean && parent == fromDir && parent == toDir

theorem redirected_move_refused (p f t : Nat) (clean : Bool) (h : p ≠ t) :
    pinnedMove p f t clean = false := by simp [pinnedMove, h]

def authorizedMove (planned locked current parent fromDir toDir : Nat) : Bool :=
  pinnedMove parent fromDir toDir (planned == locked && locked == current)

theorem changed_root_refused (p l c d f t : Nat) (h : p ≠ c) :
    authorizedMove p l c d f t = false := by
  by_cases e : p = l <;> simp_all [authorizedMove, pinnedMove]

example : authorizedMove 1 1 1 2 2 2 = true := by decide

end Chaldea.Install
