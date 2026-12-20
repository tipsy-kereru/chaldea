/-
Runtime trace replay: compare recorded unattended-orchestration runtime events against
`Chaldea.Runtime` (`Runtime.lean`).
-/
import Lean.Data.Json
import ChaldeaFormal.Runtime

namespace Chaldea.Runtime
open Lean

structure TraceEvent where
  actor : Actor
  ev : Ev
  claim : Option String
  deriving Repr

def RunStatus.name : RunStatus → String
  | .active => "active" | .completed => "completed" | .escalated => "escalated"
  | .cancelled => "cancelled" | .budgetExhausted => "budgetExhausted"

def RunStatus.all : List RunStatus :=
  [.active, .completed, .escalated, .cancelled, .budgetExhausted]

def parseActor : String → Except String Actor
  | "human" => pure .human | "manager" => pure .manager | "worker" => pure .worker
  | "reviewer" => pure .reviewer | "orca" => pure .orca
  | s => throw s!"unknown actor {s}"

def parseActionKind : String → Except String ActionKind
  | "workerTurn" => pure .workerTurn
  | "reviewerTurn" => pure .reviewerTurn
  | "coordinatorTurn" => pure .coordinatorTurn
  | s => throw s!"unknown actionKind {s}"

def checkRuntimeKeys (j : Json) (allowed : List String) : Except String Unit := do
  for ⟨k, _⟩ in (← j.getObj?).toArray do
    unless allowed.contains k do throw s!"unknown key {k}"

def parsePayload (j : Json) : Except String DeliveryPayload := do
  match (← j.getObjValAs? String "payload") with
  | "workerExited" =>
    return .workerExited (← j.getObjValAs? Nat "attempt") (← j.getObjValAs? Nat "rev")
      (← j.getObjValAs? Bool "reported")
  | "diskVerified" =>
    let a ← match ← j.getObjVal? "approval" with
      | .null => pure none
      | obj => do
        checkRuntimeKeys obj ["from", "rev"]
        pure (some (← parseActor (← obj.getObjValAs? String "from"), ← obj.getObjValAs? Nat "rev"))
    return .diskVerified (← j.getObjValAs? Nat "rev")
      ⟨← j.getObjValAs? Nat "resultRev", ← j.getObjValAs? Nat "attempt",
       ← j.getObjValAs? (List Nat) "required", ← j.getObjValAs? (List Nat) "observed",
       ← j.getObjValAs? Bool "green", ← j.getObjValAs? Nat "minimum",
       ← j.getObjValAs? Nat "executed", ← j.getObjValAs? Bool "unchanged", a,
       ← j.getObjValAs? Bool "reason", ← j.getObjValAs? Bool "substitute"⟩
  | "reviewerPass" =>
    return .reviewerPass (← j.getObjValAs? Nat "rev")
  | "permissionDenied" =>
    return .permissionDenied (← j.getObjValAs? Nat "attempt")
  | "rateLimited" =>
    return .rateLimited (← j.getObjValAs? Nat "attempt")
  | s => throw s!"unknown payload {s}"

def payloadKeys : String → List String
  | "workerExited" => ["attempt", "rev", "reported"]
  | "diskVerified" => ["rev", "resultRev", "attempt", "required", "observed", "green",
      "minimum", "executed", "unchanged", "approval", "reason", "substitute"]
  | "reviewerPass" => ["rev"]
  | "permissionDenied" | "rateLimited" => ["attempt"]
  | _ => []

def evRuntimeKeys (j : Json) (name : String) : Except String (List String) := do
  match name with
  | "scheduleAction" => pure ["epoch", "actionId", "taskId", "kind"]
  | "dispatchAction" => pure ["epoch", "actionId", "attempt"]
  | "reconcileAction" => pure ["epoch", "actionId", "outcome", "costExhausted"]
  | "receiveDelivery" =>
    let p ← j.getObjValAs? String "payload"
    pure (["epoch", "deliveryId", "taskId", "payload", "nextActionId", "nextKind"] ++ payloadKeys p)
  | "sendAck" => pure ["epoch", "deliveryId"]
  | "writeAttempt" => pure ["taskId", "inAllowedPaths", "rev"]
  | "checkFailed" | "reviewChanges" => pure ["epoch", "taskId", "escalate"]
  | "completeTask" => pure ["epoch", "taskId"]
  | "completeRun" => pure ["epoch"]
  | "resolveDecision" => pure ["taskId", "approved", "restoreVerified"]
  | "cancelRun" | "managerRestart" | "orcaAttach" | "orcaClose" => pure []
  | s => throw s!"unknown runtime event {s}"

def parseRuntimeEv (j : Json) : Except String Ev := do
  match (← j.getObjValAs? String "ev") with
  | "scheduleAction" =>
    return .scheduleAction (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "actionId")
      (← j.getObjValAs? Nat "taskId") (← parseActionKind (← j.getObjValAs? String "kind"))
  | "dispatchAction" =>
    return .dispatchAction (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "actionId")
      (← j.getObjValAs? Nat "attempt")
  | "reconcileAction" =>
    let outcome ← match (← j.getObjVal? "outcome") with
      | .null => pure none
      | v => some <$> v.getBool?
    let costExhausted ← match j.getObjVal? "costExhausted" with
      | .ok v => v.getBool?
      | .error _ => pure false
    return .reconcileAction (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "actionId")
      outcome costExhausted
  | "receiveDelivery" =>
    let nextAction ← match j.getObjVal? "nextActionId" with
      | .error _ | .ok .null => pure none
      | .ok aidJ =>
        let aid ← aidJ.getNat?
        let kind ← parseActionKind (← j.getObjValAs? String "nextKind")
        pure (some (aid, kind))
    return .receiveDelivery (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "deliveryId")
      (← j.getObjValAs? Nat "taskId") (← parsePayload j) nextAction
  | "sendAck" =>
    return .sendAck (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "deliveryId")
  | "writeAttempt" =>
    return .writeAttempt (← j.getObjValAs? Nat "taskId") (← j.getObjValAs? Bool "inAllowedPaths")
      (← j.getObjValAs? Nat "rev")
  | "checkFailed" =>
    return .checkFailed (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "taskId")
      (← j.getObjValAs? Bool "escalate")
  | "reviewChanges" =>
    return .reviewChanges (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "taskId")
      (← j.getObjValAs? Bool "escalate")
  | "completeTask" =>
    return .completeTask (← j.getObjValAs? Nat "epoch") (← j.getObjValAs? Nat "taskId")
  | "completeRun" =>
    return .completeRun (← j.getObjValAs? Nat "epoch")
  | "resolveDecision" =>
    let restoreVerified ← match j.getObjVal? "restoreVerified" with
      | .ok v => v.getBool?
      | .error _ => pure false
    return .resolveDecision (← j.getObjValAs? Nat "taskId") (← j.getObjValAs? Bool "approved")
      restoreVerified
  | "cancelRun" => pure .cancelRun
  | "managerRestart" => pure .managerRestart
  | "orcaAttach" => pure .orcaAttach
  | "orcaClose" => pure .orcaClose
  | s => throw s!"unknown runtime event {s}"

def Ev.name : Ev → String
  | .scheduleAction .. => "scheduleAction" | .dispatchAction .. => "dispatchAction"
  | .reconcileAction .. => "reconcileAction" | .receiveDelivery .. => "receiveDelivery"
  | .sendAck .. => "sendAck" | .writeAttempt .. => "writeAttempt"
  | .checkFailed .. => "checkFailed" | .reviewChanges .. => "reviewChanges"
  | .completeTask .. => "completeTask" | .completeRun .. => "completeRun"
  | .resolveDecision .. => "resolveDecision" | .cancelRun => "cancelRun"
  | .managerRestart => "managerRestart" | .orcaAttach => "orcaAttach" | .orcaClose => "orcaClose"

/-- Manager actions whose silent rejection indicates a claimed-vs-model divergence. -/
def Ev.isStrictAction : Ev → Bool
  | .scheduleAction .. | .dispatchAction .. | .reconcileAction .. | .sendAck ..
  | .checkFailed .. | .reviewChanges .. | .completeTask .. | .completeRun .. => true
  | _ => false

def parseTraceEvent (j : Json) : Except String TraceEvent := do
  let evName ← j.getObjValAs? String "ev"
  checkRuntimeKeys j (["from", "ev", "claim"] ++ (← evRuntimeKeys j evName))
  let claim ← match j.getObjVal? "claim" with
    | .ok c => do
      let c ← c.getStr?
      unless RunStatus.all.any (·.name == c) do throw s!"unknown claimed runStatus {c}"
      pure (some c)
    | .error _ => pure none
  return { actor := ← parseActor (← j.getObjValAs? String "from"),
           ev := ← parseRuntimeEv j, claim }

structure RuntimeDivergence where
  index : Nat
  claimed : String
  model : String

structure RuntimeOutcome where
  final : St
  firstDivergence : Option RuntimeDivergence

def replayRuntime (taskIds : List TaskId) (budget : Nat) (events : List TraceEvent) : RuntimeOutcome :=
  let (_, st, d) := events.foldl (init := (0, St.init taskIds budget, (none : Option RuntimeDivergence)))
    fun (i, s, d) te =>
      let s' := step s te.actor te.ev
      let badProof := match te.ev with
        | .receiveDelivery _ did tid (.diskVerified rev e) _ =>
          !s.processedIds.contains did && (te.actor != .manager || !e.valid rev ||
            s'.tasks == s.tasks || (findTask s'.tasks tid).bind TaskRec.verifiedRev != some rev)
        | _ => false
      let rejected : Option RuntimeDivergence :=
        if badProof = true ∨ (te.actor = .manager ∧ te.ev.isStrictAction ∧ s' = s) then
          some ⟨i, s!"{te.ev.name} applied", s!"{te.ev.name} rejected in {s.runStatus.name}"⟩
        else none
      let contradicted : Option RuntimeDivergence := te.claim.bind fun c =>
        if c == s'.runStatus.name then none else some ⟨i, c, s'.runStatus.name⟩
      (i + 1, s', d <|> rejected <|> contradicted)
  { final := st, firstDivergence := d }

def RuntimeOutcome.toJson (o : RuntimeOutcome) : Json :=
  Json.mkObj [
    ("runStatus", o.final.runStatus.name),
    ("ownerEpoch", o.final.ownerEpoch),
    ("turnsUsed", o.final.turnsUsed),
    ("completions", o.final.completions),
    ("openDecisions", o.final.decisions.length),
    ("firstDivergence", match o.firstDivergence with | some d => Lean.toJson d.index | none => Json.null)
  ]

end Chaldea.Runtime
