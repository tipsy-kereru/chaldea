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

-- Versions are ranks in the numeric release order. Publishing a package never
-- rewrites the selected version, even for a project using global storage.
structure Selection where
  version : Nat
  global : Bool
  deriving DecidableEq

structure Request where
  target : Selection
  check : Bool
  approved : Bool
  locked : Bool
  owned : Bool
  unchanged : Bool
  registered : Bool
  verified : Bool

def publish (packages : Nat → File) (p : Selection) (v hash : Nat) (apply : Bool) :=
  (fun n => if apply && n == v && packages n == none then some hash else packages n, p)

theorem publish_preserves_project (pk : Nat → File) (p : Selection) (v h : Nat) (a : Bool) :
    (publish pk p v h a).2 = p := rfl

theorem package_immutable (pk : Nat → File) (p : Selection) (v h n x : Nat) (a : Bool)
    (used : pk n = some x) : (publish pk p v h a).1 n = some x := by
  simp [publish, used]

-- Exact catalog identities (including legacy mappings), not skill counts.
-- The historical shape is only for a verified installed release, never a source.
inductive Catalog where
  | current | stable041 | other
  deriving DecidableEq

def readable (catalog : Catalog) (v041 installed origin launcher : Bool) : Bool :=
  origin && launcher && (decide (catalog = .current) ||
    (v041 && installed && decide (catalog = .stable041)))

theorem historical_requires_evidence (c : Catalog) (v i o l : Bool)
    (old : c ≠ .current) (ok : readable c v i o l = true) :
    c = .stable041 ∧ v = true ∧ i = true ∧ o = true ∧ l = true := by
  simp [readable, old] at ok
  grind

-- When a local request also supplies a source at the selected version,
-- a verified shared package can stand in only for that exact inventory.
def localMatch (shared : Catalog) (source : Option Catalog) : Bool :=
  match source with
  | none => true
  | some c => decide (c = .current ∧ shared = c)

theorem local_source_not_substituted (shared source : Catalog)
    (ok : localMatch shared (some source) = true) :
    source = .current ∧ shared = source := by
  simpa [localMatch] using ok

example : localMatch .stable041 (some .current) = false := by decide
example : localMatch .stable041 none = true := by decide
example : localMatch .current (some .current) = true := by decide

-- Explicit re-pinning is independent of publishing the new launcher.
def pinnedTarget (old next : Nat) (repin verified : Bool) : Nat :=
  if repin && verified && decide (old ≤ next) then next else old

theorem pin_preserved (old next : Nat) (verified : Bool) :
    pinnedTarget old next false verified = old := by simp [pinnedTarget]

example : readable .stable041 true true true true = true := by decide
example : readable .stable041 true false true true = false := by decide
example : readable .other true true true true = false := by decide
example : pinnedTarget 41 42 true (readable .current false true true true) = 42 := by decide

def select (p : Selection) (r : Request) : Selection :=
  if !r.check && r.approved && r.locked && r.owned && r.unchanged && !r.registered &&
     r.verified && decide (p.version ≤ r.target.version) then r.target else p

theorem change_requires_authority (p : Selection) (r : Request) (h : select p r ≠ p) :
    r.check = false ∧ r.approved = true ∧ r.locked = true ∧ r.owned = true ∧
    r.unchanged = true ∧ r.registered = false ∧ r.verified = true ∧
    p.version ≤ (select p r).version := by
  unfold select at *
  split <;> simp_all <;> grind

-- A failed transaction restores the original selection only while the
-- destination is still the value this transaction wrote.
def rollbackSelection (original written current : Selection) : Selection :=
  if current = written then original else current

theorem restore_failed (p : Selection) (r : Request) :
    rollbackSelection p (select p r) (select p r) = p := by simp [rollbackSelection]

theorem keep_concurrent_selection (p w c : Selection) (h : c ≠ w) :
    rollbackSelection p w c = c := by simp [rollbackSelection, h]

-- Even a direct workflow cannot bypass a different engine's registration.
def eligibleEngine (registered : Option Nat) (engine : Nat) (bound : Bool) : Bool :=
  match registered with
  | some v => bound && engine == v
  | none => !bound

theorem registered_requires_match (v e : Nat) (b : Bool)
    (ok : eligibleEngine (some v) e b = true) : b = true ∧ e = v := by
  simpa [eligibleEngine] using ok

example : select ⟨1, false⟩ ⟨⟨2, true⟩, false, true, true, true, true, false, true⟩ =
    ⟨2, true⟩ := by decide
example : eligibleEngine (some 2) 2 true = true := by decide
example : eligibleEngine (some 2) 3 false = false := by decide

-- A private multi-version installation admits only registered handoffs.
-- Unregistered direct workflows stay in a separate, standalone namespace.
def admitEngine (managed : Bool) (registered : Option Nat) (engine : Nat) (bound : Bool) : Bool :=
  (!managed || bound) && eligibleEngine registered engine bound

theorem managed_requires_registration (r : Option Nat) (e : Nat) (b : Bool)
    (ok : admitEngine true r e b = true) : b = true ∧ r = some e := by
  cases r <;> simp [admitEngine, eligibleEngine] at * <;> grind

example : admitEngine true (some 2) 2 true = true := by decide
example : admitEngine true none 2 false = false := by decide
example : admitEngine false none 2 false = true := by decide

-- A caller-selected home or an installed launcher wins. A broken receipt
-- cannot silently send a new selection to the platform default.
def discoverHome (selected registered : Option Nat) (verified : Bool) (fallback : Nat) :
    Option Nat :=
  match selected, registered with
  | some h, _ => some h
  | none, some h => if verified then some h else none
  | none, none => some fallback

theorem invalid_registration_holds (h d : Nat) :
    discoverHome none (some h) false d = none := rfl

theorem selected_home_wins (h d : Nat) (r : Option Nat) (v : Bool) :
    discoverHome (some h) r v d = some h := rfl

def registerHome (current : Option Nat) (h : Nat) (approved published : Bool) : Option Nat :=
  if current.isNone && approved && published then some h else current

theorem registration_requires_publication (r : Option Nat) (h : Nat) (a p : Bool)
    (changed : registerHome r h a p ≠ r) :
    r = none ∧ a = true ∧ p = true := by
  cases r <;> simp [registerHome] at * <;> grind

example : discoverHome none (registerHome none 2 true true) true 1 = some 2 := by decide

end Chaldea.Install
