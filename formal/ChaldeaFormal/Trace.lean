/-
Trace replay: compare a coordinator's claimed phases with the `chal:run` model.

A fixture is a delivered-message log. Each message has a delivery ID, the actual sender role,
one model event and, optionally, the phase the coordinator claimed after processing it.
-/
import Lean.Data.Json
import ChaldeaFormal.Run

namespace Chaldea
open Lean

structure Msg where
  id : Nat
  sender : Role
  ev : Ev
  claim : Option String
  deriving Repr

/-- Message layer: a delivery ID is processed once, so redelivery of the same message is inert.
Deduplication is by ID, never by subject. -/
def process (p : List Nat × St) (m : Msg) : List Nat × St :=
  if m.id ∈ p.1 then p else (m.id :: p.1, step p.2 m.sender m.ev)

theorem process_idem (p : List Nat × St) (m : Msg) :
    process (process p m) m = process p m := by
  unfold process
  split <;> simp_all

def Phase.name : Phase → String
  | .instructionReceived => "instructionReceived" | .milestoneSelection => "milestoneSelection"
  | .development => "development" | .verificationGate => "verificationGate"
  | .delivery => "delivery" | .reviewCycle => "reviewCycle" | .repair => "repair"
  | .revalidation => "revalidation" | .completionDecision => "completionDecision"
  | .nextMilestone => "nextMilestone" | .escalation => "escalation" | .finished => "finished"

def Phase.all : List Phase :=
  [.instructionReceived, .milestoneSelection, .development, .verificationGate, .delivery,
   .reviewCycle, .repair, .revalidation, .completionDecision, .nextMilestone, .escalation,
   .finished]

def parseRole : String → Except String Role
  | "coordinator" => pure .coordinator | "worker" => pure .worker
  | "reviewer" => pure .reviewer | "human" => pure .human
  | s => throw s!"unknown role {s}"

def parseVerdict : String → Except String Verdict
  | "pass" => pure .pass | "conditionalPass" => pure .conditionalPass
  | "requestChanges" => pure .requestChanges
  | s => throw s!"unknown verdict {s}"

def parseEv (j : Json) : Except String Ev := do
  match (← j.getObjValAs? String "ev") with
  | "scopeFixed" => pure .scopeFixed
  | "dodReady" => pure .dodReady
  | "observe" => return .observe (← j.getObjValAs? Nat "rev")
  | "checks" =>
    -- the result must be explicit: `null` when every required check passed, else a signature
    let failure ← match (← j.getObjVal? "failure") with
      | .null => pure none
      | f => some <$> f.getNat?
    return .checks (← j.getObjValAs? Nat "rev") failure
  | "deliver" => pure .deliver
  | "verdict" =>
    return .verdict (← j.getObjValAs? Nat "round") (← j.getObjValAs? Nat "rev")
      (← parseVerdict (← j.getObjValAs? String "verdict"))
  | "grantMerge" => pure .grantMerge
  | "merge" => pure .merge
  | "confirmComplete" => pure .confirmComplete
  | "queue" => return .queue (← j.getObjValAs? Bool "more")
  | "newScope" => pure .newScope
  | "workerDone" => return .workerDone (← j.getObjValAs? Nat "rev")
  | "carry" =>
    -- every fact must be explicit, so a lossy conversion cannot make a carry valid
    let fact := j.getObjValAs? Bool
    return .carry (← j.getObjValAs? Nat "origin") (← j.getObjValAs? Nat "rev")
      { disjoint := ← fact "disjoint", sameDelta := ← fact "sameDelta",
        optIn := ← fact "optIn", securityFree := ← fact "securityFree" }
  | s => throw s!"unknown event {s}"

/-- Keys an event may carry besides `id`, `from`, `ev` and `claim`. -/
def evKeys : String → List String
  | "observe" | "workerDone" => ["rev"]
  | "checks" => ["rev", "failure"]
  | "verdict" => ["round", "rev", "verdict"]
  | "queue" => ["more"]
  | "carry" => ["origin", "rev", "disjoint", "sameDelta", "optIn", "securityFree"]
  | _ => []

/-- Reject unknown keys, so that a misspelled `claim` cannot silently disable checking. -/
def checkKeys (j : Json) (allowed : List String) : Except String Unit := do
  for ⟨k, _⟩ in (← j.getObj?).toArray do
    unless allowed.contains k do throw s!"unknown key {k}"

def Ev.name : Ev → String
  | .scopeFixed => "scopeFixed" | .dodReady => "dodReady" | .observe _ => "observe"
  | .checks _ _ => "checks" | .deliver => "deliver" | .verdict _ _ _ => "verdict"
  | .grantMerge => "grantMerge" | .merge => "merge" | .confirmComplete => "confirmComplete"
  | .queue _ => "queue" | .newScope => "newScope" | .workerDone _ => "workerDone"
  | .carry _ _ _ => "carry"

/-- Coordinator actions whose rejection by the model is itself a divergence. -/
def Ev.isAction : Ev → Bool
  | .dodReady | .checks _ _ | .deliver | .merge | .confirmComplete | .queue _
  | .carry _ _ _ => true
  | _ => false

def parseMsg (j : Json) : Except String Msg := do
  checkKeys j (["id", "from", "ev", "claim"] ++ evKeys (← j.getObjValAs? String "ev"))
  let claim ← match j.getObjVal? "claim" with
    | .ok c => do
      let c ← c.getStr?
      unless Phase.all.any (·.name == c) do throw s!"unknown claimed phase {c}"
      pure (some c)
    | .error _ => pure none
  return { id := ← j.getObjValAs? Nat "id", sender := ← parseRole (← j.getObjValAs? String "from"),
           ev := ← parseEv j, claim }

structure Divergence where
  /-- 0-based position in `messages`. -/
  index : Nat
  /-- Delivery ID of that message. -/
  id : Nat
  claimed : String
  model : String

structure Outcome where
  final : St
  firstDivergence : Option Divergence

/-- Replay messages from the initial state and record the first divergence: a new coordinator
action the model rejects, or a claimed phase the model contradicts. -/
def replay (msgs : List Msg) : Outcome :=
  let (_, p, d) := msgs.foldl (init := (0, ([], St.init), (none : Option Divergence)))
    fun (i, p, d) m =>
      let p' := process p m
      let rejected : Option Divergence :=
        if m.id ∉ p.1 ∧ m.sender = .coordinator ∧ m.ev.isAction ∧ p'.2 = p.2 then
          some ⟨i, m.id, s!"{m.ev.name} applied", s!"{m.ev.name} rejected in {p.2.phase.name}"⟩
        else none
      let contradicted : Option Divergence := m.claim.bind fun c =>
        if c == p'.2.phase.name then none else some ⟨i, m.id, c, p'.2.phase.name⟩
      (i + 1, p', d <|> rejected <|> contradicted)
  { final := p.2, firstDivergence := d }

def Outcome.toJson (o : Outcome) : Json :=
  Json.mkObj [("phase", o.final.phase.name), ("completions", o.final.completions),
    ("merged", o.final.mergedAt.isSome),
    ("firstDivergence", match o.firstDivergence with | some d => Lean.toJson d.index | none => Json.null)]

end Chaldea
