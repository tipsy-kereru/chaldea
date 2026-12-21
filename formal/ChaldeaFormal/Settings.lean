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

structure Control where
  sequence : Nat
  explicitUser : Bool
  reviewer : Bool
  previewRequired : Bool
  confirmed : Bool

-- Reserve the event before prompting. A refused confirmation is not reusable.
def accept (last : Nat) (c : Control) : Nat × Bool :=
  if c.explicitUser ∧ ¬c.reviewer ∧ last < c.sequence then
    (c.sequence, !c.previewRequired || c.confirmed)
  else (last, false)

theorem accepted_control (last : Nat) (c : Control) (h : (accept last c).2 = true) :
    c.explicitUser ∧ ¬c.reviewer ∧ last < c.sequence ∧
      (c.previewRequired = true → c.confirmed = true) := by
  unfold accept at h
  split at h
  · rename_i ok
    refine ⟨ok.1, ok.2.1, ok.2.2, ?_⟩
    intro required
    simpa [required] using h
  · contradiction

theorem no_replay (last : Nat) (c : Control) :
    (accept (accept last c).1 c).2 = false := by
  unfold accept
  split <;> simp_all

example : accept 0 ⟨1, true, false, true, true⟩ = (1, true) := by decide
example : accept 0 ⟨1, true, false, true, false⟩ = (1, false) := by decide

-- A checkpoint stores preferences and delivery bookkeeping, never authority.
structure Checkpoint where
  identity : Nat
  preference : Option Mode
  cursor : Nat
  lifetime : Nat
  acknowledged : Option Mode
  deriving DecidableEq

def restore (identity : Option Nat) (entry : Checkpoint) : Option Checkpoint :=
  if identity = some entry.identity then some entry else none

theorem exact_only (key : Option Nat) (entry : Checkpoint)
    (h : restore key entry ≠ none) : key = some entry.identity := by
  unfold restore at h
  split at h <;> simp_all

theorem ambiguous_never_restored (entry : Checkpoint) : restore none entry = none := by
  simp [restore]

def beginEpoch (e : Checkpoint) (n : Nat) : Checkpoint :=
  if e.lifetime < n then {e with lifetime := n, acknowledged := none} else e

-- Second component: the delivery callback was invoked, not necessarily accepted.
def deliver (e : Checkpoint) (n : Nat) (m : Option Mode) (ok : Bool) : Checkpoint × Bool :=
  let active := beginEpoch e n
  if n < e.lifetime ∨ active.acknowledged = m then (active, false)
  else (if ok then {active with acknowledged := m} else active, true)

theorem stale_ack (e : Checkpoint) (n : Nat) (m : Option Mode) (ok : Bool)
    (h : n < e.lifetime) : deliver e n m ok = (e, false) := by
  simp [deliver, beginEpoch, h, Nat.not_lt.mpr (Nat.le_of_lt h)]

theorem unchanged_cursor (e : Checkpoint) (n : Nat) (m : Option Mode) (ok : Bool) :
    (deliver e n m ok).1.cursor = e.cursor := by
  have stable : (beginEpoch e n).cursor = e.cursor := by
    unfold beginEpoch
    split <;> rfl
  simp only [deliver]
  split <;> cases ok <;> exact stable

theorem acknowledged_suppresses_callback (e : Checkpoint) (n : Nat) (m : Option Mode) :
    (deliver (deliver e n m true).1 n m true).2 = false := by
  rcases Nat.lt_trichotomy n e.lifetime with h | h | h
  · simp [stale_ack e n m true h]
  · subst n
    by_cases same : e.acknowledged = m <;> simp [deliver, beginEpoch, same]
  · have notStale := Nat.not_lt.mpr (Nat.le_of_lt h)
    cases m <;> simp [deliver, beginEpoch, h, notStale]

theorem failure_retries_after_compact (e : Checkpoint) (n : Nat) (m : Mode)
    (h : e.lifetime < n) :
    let failed := (deliver e n (some m) false).1
    failed.lifetime = n ∧ failed.acknowledged = none ∧
      (deliver failed n (some m) true).2 = true := by
  simp [deliver, beginEpoch, h, Nat.not_lt.mpr (Nat.le_of_lt h)]

example : restore (some 2) ⟨2, some .off, 5, 1, none⟩ =
    some ⟨2, some .off, 5, 1, none⟩ := by decide

-- A native dialog can outlive its originating branch or extension instance.
structure NativeView where
  generation : Nat
  session : Nat
  leaf : Nat
  deriving DecidableEq

def appendOverride (opened current : NativeView) (interactive editable confirmed : Bool) : Bool :=
  interactive && editable && confirmed && decide (opened = current)

theorem append_requires_current_control (a b : NativeView) (i e c : Bool)
    (h : appendOverride a b i e c = true) :
    a = b ∧ i = true ∧ e = true ∧ c = true := by
  simp [appendOverride] at h
  exact ⟨h.2, h.1.1.1, h.1.1.2, h.1.2⟩

example : appendOverride ⟨1, 2, 3⟩ ⟨1, 2, 3⟩ true true true = true := by decide
example : appendOverride ⟨1, 2, 3⟩ ⟨2, 2, 3⟩ true true true = false := by decide

-- Hook output is an emission, never an acknowledgement or a grant.
structure Emission where
  guidance : Option Mode
  seen : List Nat
  deriving DecidableEq

-- Persist this transition even if reading the new preferences then fails.
def loss (j : Emission) (id : Nat) : Emission :=
  if id ∈ j.seen then j else ⟨none, id :: j.seen⟩

def emit (j : Emission) (g : Option Mode) : Emission × Bool :=
  (⟨g, j.seen⟩, decide (j.guidance ≠ g))

theorem repeated_hook_silent (j : Emission) (s : Option Mode) :
    (emit (emit j s).1 s).2 = false := by simp [emit]

theorem compact_restores (j : Emission) (id : Nat) (m : Mode)
    (fresh : id ∉ j.seen) : (emit (loss j id) (some m)).2 = true := by
  simp [loss, emit, fresh]

theorem delayed_compact (j : Emission) (a b : Nat) (m : Mode) :
    let current := (emit (loss (loss j a) b) (some m)).1
    (emit (loss current a) (some m)).2 = false ∧
    (emit (loss current a) none).2 = true := by
  have seen : a ∈ (loss (loss j a) b).seen := by
    unfold loss
    split <;> split <;> simp_all
  generalize loss (loss j a) b = prior at seen ⊢
  simp [emit, loss, seen]

def recordFor (parent child : Emission) (isChild : Bool) : Emission :=
  if isChild then child else parent

theorem no_parent_inheritance (a b child : Emission) :
    recordFor a child true = recordFor b child true := by rfl

example : emit (loss ⟨some .auto, []⟩ 1) (some .auto) =
    (⟨some .auto, [1]⟩, true) := by decide

-- Unix flock belongs to the open file description, not a particular fd.
-- An inherited duplicate keeps a close-only lock until the last close.
structure FileLock where
  handles : Nat
  held : Bool
  deriving DecidableEq

def closeFd (f : FileLock) : FileLock :=
  ⟨f.handles - 1, f.held && decide (1 < f.handles)⟩

def releaseGuard (f : FileLock) : FileLock :=
  closeFd { f with held := false }

theorem no_inherited_lock (copies : Nat) :
    releaseGuard ⟨copies + 1, true⟩ = ⟨copies, false⟩ := by
  simp [releaseGuard, closeFd]

example : closeFd ⟨2, true⟩ = ⟨1, true⟩ := by decide
example : releaseGuard ⟨2, true⟩ = ⟨1, false⟩ := by decide

-- Codex supplies a turn ID on PostCompact, not on SessionStart.
-- A repeated loss token cannot authorize another restoration.
def postCompact (j : Emission) (turn : Nat) : Option Emission :=
  if turn ∈ j.seen then none else some (loss j turn)

theorem post_restores_once (j : Emission) (turn : Nat) (m : Mode)
    (fresh : turn ∉ j.seen) :
    ∃ pending, postCompact j turn = some pending ∧
      (emit pending (some m)).2 = true ∧
      (emit (emit pending (some m)).1 (some m)).2 = false ∧
      postCompact (emit pending (some m)).1 turn = none := by
  refine ⟨loss j turn, ?_, compact_restores j turn m fresh, repeated_hook_silent _ _, ?_⟩
  · simp [postCompact, fresh]
  · simp [postCompact, emit, loss, fresh]

example : postCompact ⟨some .auto, [2]⟩ 3 = some ⟨none, [3, 2]⟩ := by decide
example : postCompact ⟨some .auto, [2]⟩ 2 = none := by decide

-- A CLI prompt can nominate a step but cannot confirm context loss.
structure CompactCandidate where
  journal : Emission
  pending : Bool
  deriving DecidableEq

def nominate (c : CompactCandidate) (step : Nat) : CompactCandidate :=
  if step ∈ c.journal.seen then c
  else ⟨{ c.journal with seen := step :: c.journal.seen }, true⟩

def finishCompact (c : CompactCandidate) (confirmed : Bool) : CompactCandidate :=
  ⟨if c.pending && confirmed then { c.journal with guidance := none } else c.journal, false⟩

theorem text_cannot_clear (c : CompactCandidate) (n : Nat) :
    (finishCompact (nominate c n) false).journal.guidance = c.journal.guidance := by
  simp [finishCompact, nominate]
  split <;> rfl

theorem stop_consumes_once (c : CompactCandidate) (n : Nat) (fresh : n ∉ c.journal.seen) :
    let done := finishCompact (nominate c n) true
    done.journal.guidance = none ∧ done.pending = false ∧ nominate done n = done := by
  simp [nominate, finishCompact, fresh]

example : finishCompact ⟨⟨some .auto, [1]⟩, false⟩ true =
    ⟨⟨some .auto, [1]⟩, false⟩ := by decide

-- The compact request itself sees preferences before confirmation.
def refreshCandidate (c : CompactCandidate) (mode : Option Mode) : CompactCandidate × Bool :=
  let out := emit c.journal mode
  (⟨out.1, c.pending⟩, out.2)

theorem retire_before_compact (j : Emission) (step : Nat) (old : Mode)
    (active : j.guidance = some old) (fresh : step ∉ j.seen) :
    let out := refreshCandidate (nominate ⟨j, false⟩ step) none
    out.2 = true ∧ out.1.pending = true ∧ (refreshCandidate out.1 none).2 = false := by
  simp [refreshCandidate, nominate, emit, active, fresh]

example : (refreshCandidate ⟨⟨some .auto, [1]⟩, true⟩ none).2 = true := by decide

-- The scheduler has already reserved this attempt. Preferences can decorate it,
-- never reserve another attempt or change a reviewer into a writer.
structure Assignment where
  attempt : Nat
  epoch : Nat
  round : Nat
  remaining : Nat
  reviewer : Bool
  candidate : Nat
  deriving DecidableEq

def managed (a : Assignment) (active : Bool) (epoch disk : Nat) (m : Mode) :
    Option (Assignment × Mode) :=
  if active ∧ a.epoch = epoch ∧ (a.reviewer → a.candidate = disk)
    then some (a, m) else none

theorem managed_preserves (a b : Assignment) (active : Bool) (epoch disk : Nat) (m n : Mode)
    (ok : managed a active epoch disk m = some (b, n)) :
    b = a ∧ active ∧ b.epoch = epoch ∧ (b.reviewer → b.candidate = disk) := by
  unfold managed at ok
  split at ok
  · rename_i h
    cases ok
    exact ⟨rfl, h⟩
  · contradiction

example : managed ⟨4, 2, 1, 3, true, 7⟩ true 2 8 .supervised = none := by decide
example : managed ⟨4, 2, 1, 3, true, 7⟩ true 2 7 .off =
    some (⟨4, 2, 1, 3, true, 7⟩, .off) := by decide

-- A different model is not evidence of a different session.
def independent (worker reviewer : Option Nat) : Bool :=
  match worker, reviewer with
  | some w, some r => w != r
  | _, _ => false

theorem distinct_receipts (w r : Option Nat) (ok : independent w r = true) :
    w.isSome ∧ r.isSome ∧ w ≠ r := by
  cases w <;> cases r <;> simp_all [independent]

example : independent (some 4) (some 5) = true := by decide
example : independent (some 4) (some 4) = false := by decide

-- Retry and fallback append receipts; they do not replace earlier contributors.
def separated (workers : List (Option Nat)) (reviewer : Option Nat) : Prop :=
  ∀ w ∈ workers, independent w reviewer = true

theorem retry_retains_conflict (workers later : List (Option Nat)) (r : Option Nat)
    (bad : ¬ separated workers r) : ¬ separated (workers ++ later) r := by
  intro ok
  exact bad (fun w hw => ok w (List.mem_append_left _ hw))

example : ¬ separated [some 1, some 2, some 3] (some 2) := by
  intro ok
  have := ok (some 2) (by simp)
  contradiction

-- One serialized admission, counting unresolved owners as occupied slots.
def admit (roleCount heavyCount roleCap heavyCap floor : Nat) (available : Option Nat) : Bool :=
  match available with
  | none => false
  | some free => decide (roleCount < roleCap ∧ heavyCount < heavyCap ∧ floor ≤ free)

theorem admitted_bounds (r h rc hc floor : Nat) (m : Option Nat)
    (ok : admit r h rc hc floor m = true) :
    r + 1 ≤ rc ∧ h + 1 ≤ hc ∧ ∃ free, m = some free ∧ floor ≤ free := by
  cases m <;> simp_all [admit] <;> omega

theorem no_overbooking (r cap floor free : Nat) :
    admit r cap (r+1) cap floor (some free) = false := by simp [admit]

example : admit 1 1 2 2 4096 (some 4096) = true := by decide
example : admit 0 0 2 1 4096 none = false := by decide

-- Zero denotes an unset floor. A required reading must satisfy both layers.
structure Resource where
  host : Nat
  project : Nat
  available : Option Nat

def meetsFloor (x : Resource) : Bool :=
  decide (max x.host x.project ≤ x.available.getD 0)

theorem required_reading (x : Resource) (required : 0 < x.host ∨ 0 < x.project)
    (ok : meetsFloor x = true) :
    ∃ n, x.available = some n ∧ x.host ≤ n ∧ x.project ≤ n := by
  cases h : x.available <;> simp [meetsFloor, h] at ok ⊢ <;> omega

-- Slots remain held, but a previous sample cannot satisfy the launch check.
def floorsReady (memory disk cpu : Resource) : Bool :=
  meetsFloor memory && meetsFloor disk && meetsFloor cpu

theorem all_floors_required (m d c : Resource) (ok : floorsReady m d c = true) :
    meetsFloor m = true ∧ meetsFloor d = true ∧ meetsFloor c = true := by
  simp [floorsReady] at ok
  exact ⟨ok.1.1, ok.1.2, ok.2⟩

example : floorsReady ⟨2, 0, some 2⟩ ⟨4, 8, some 8⟩ ⟨4, 2, some 4⟩ = true := by decide
example : floorsReady ⟨0, 0, none⟩ ⟨4, 8, none⟩ ⟨4, 2, some 4⟩ = false := by decide
example : floorsReady ⟨0, 0, none⟩ ⟨4, 8, some 8⟩ ⟨4, 2, some 3⟩ = false := by decide

-- Resource admission is not permission. Recheck the live lease at each DoD spawn.
def verifyLaunch (active : Bool) (owner expected reported disk : Nat) : Bool :=
  active && owner == expected && reported == disk

theorem denied_after_wait (active : Bool) (owner expected reported disk : Nat)
    (stop : active = false ∨ owner ≠ expected ∨ reported ≠ disk) :
    verifyLaunch active owner expected reported disk = false := by
  simp [verifyLaunch]
  grind

example : verifyLaunch true 3 3 9 9 = true := by decide
example : verifyLaunch true 4 3 9 9 = false := by decide

-- Takeover changes the epoch, not the worktree's in-flight reservation.
def mayRetry (occupied active : Bool) (epoch owner candidate disk : Nat) : Bool :=
  !occupied && verifyLaunch active owner epoch candidate disk

theorem takeover_waits (active : Bool) (e owner c d : Nat) :
    mayRetry true active e owner c d = false := by simp [mayRetry]

example : mayRetry false true 4 4 9 9 = true := by decide

-- Only observations made under the command's reservation can count against it.
inductive Audit where
  | retry | failure | verified
  deriving DecidableEq

def audit (admitted held passed : Bool) (candidate disk : Nat) : Audit :=
  if admitted && held then
    if passed && candidate == disk then .verified else .failure
  else .retry

theorem denial_preserves_retry (admitted held passed : Bool) (candidate disk : Nat)
    (denied : admitted = false ∨ held = false) :
    audit admitted held passed candidate disk = .retry := by
  rcases denied with h | h <;> simp [audit, h]

theorem audited_revision (admitted held passed : Bool) (candidate disk : Nat)
    (ok : audit admitted held passed candidate disk = .verified) :
    admitted ∧ held ∧ passed ∧ candidate = disk := by
  unfold audit at ok
  split at ok
  · split at ok <;> simp_all
  · contradiction

example : audit true true true 7 8 = .failure := by decide
example : audit true true true 7 7 = .verified := by decide
example : audit false false false 7 8 = .retry := by decide

-- A dispatch transaction publishes the reservation only after final admission.
inductive Stage where
  | prepared | reserved | worker | verification | review
  deriving DecidableEq

def reserveTurn (approved : Bool) (turns : Nat) : Stage × Nat :=
  (if approved then .reserved else .prepared, turns)

theorem denied_keeps_preparation (turns : Nat) :
    reserveTurn false turns = (.prepared, turns) := rfl

-- At the spawn boundary use the live permit and the current settings/sample.
-- A committed turn is never rolled back to prepared, even on definitive denial.
def spawnReady (held current : Bool) (memory disk cpu : Resource) : Bool :=
  held && current && floorsReady memory disk cpu

theorem spawn_requires_live_capacity (h s : Bool) (m d c : Resource)
    (ok : spawnReady h s m d c = true) :
    h = true ∧ s = true ∧ meetsFloor m = true ∧ meetsFloor d = true ∧ meetsFloor c = true := by
  simp [spawnReady] at ok
  exact ⟨ok.1.1, ok.1.2, all_floors_required m d c ok.2⟩

inductive Launch where
  | interrupted | started | hold
  deriving DecidableEq

def spawnTurn (held current : Bool) (m d c : Resource) (receipt : Bool) (turns : Nat) :
    Launch × Nat :=
  if spawnReady held current m d c then
    (if receipt then .started else .hold, turns)
  else (.interrupted, turns)

theorem committed_denial (h s receipt : Bool) (m d c : Resource) (turns : Nat)
    (denied : floorsReady m d c = false) :
    spawnTurn h s m d c receipt turns = (.interrupted, turns) := by
  simp [spawnTurn, spawnReady, denied]

theorem uncertain_launch_held (h s : Bool) (m d c : Resource) (turns : Nat)
    (ready : spawnReady h s m d c = true) :
    spawnTurn h s m d c false turns = (.hold, turns) := by
  simp [spawnTurn, ready]

example : spawnReady true true ⟨0, 0, none⟩ ⟨2, 3, some 3⟩ ⟨1, 0, some 1⟩ = true := by decide
example : spawnReady true true ⟨0, 0, none⟩ ⟨2, 3, some 2⟩ ⟨1, 0, some 1⟩ = false := by decide

-- The path check precedes the report receipt; recovery reads this single durable stage.
def afterReceipt (audited reported : Bool) : Stage :=
  if audited && reported then .verification else .worker

theorem retry_requires_audit (a r : Bool) :
    afterReceipt a r = .verification ↔ a ∧ r := by
  cases a <;> cases r <;> decide

example : afterReceipt true true ≠ .worker := by decide
example : reserveTurn true 2 = (.reserved, 2) := by decide

-- Neither an epoch change nor a retry can erase an unsettled failure.
def releaseAudit (failed recorded : Bool) : Bool := !failed || recorded

theorem failed_requires_receipt (recorded : Bool)
    (released : releaseAudit true recorded) : recorded := by
  simpa [releaseAudit] using released

def invalidateReport (stable : Bool) (candidate disk : Nat) : Bool :=
  stable && candidate != disk

theorem preserve_unstable (candidate disk : Nat) :
    invalidateReport false candidate disk = false := rfl

example : releaseAudit true false = false := by decide
example : releaseAudit true true = true := by decide
example : invalidateReport true 3 4 = true := by decide

-- Only real observation drift defers a same-candidate check across takeover.
def diskFailures (sameObservations checkPassed : Bool) (prior : Nat) : Nat :=
  if sameObservations && !checkPassed then prior + 1 else prior

theorem stable_failure_counts (prior : Nat) :
    diskFailures true false prior = prior + 1 := rfl

example : diskFailures true false 2 = 3 := by decide
example : diskFailures false false 2 = 2 := by decide

-- Failure settlement is part of the worker receipt, not a new budgeted turn.
def settleDisk (turns prior : Nat) (passed : Bool) : Nat × Nat :=
  (turns, diskFailures true passed prior)

theorem settle_at_cap (cap : Nat) :
    settleDisk cap 2 false = (cap, 3) := rfl

example : settleDisk 3 2 false = (3, 3) := by decide

end Chaldea.Settings
