import ChaldeaFormal.Trace
import ChaldeaFormal.RuntimeTrace

open Lean Chaldea

private def runCoordinatorSuite (dir expectedPath : String) : IO UInt32 := do
  let expected ← IO.ofExcept (Json.parse (← IO.FS.readFile expectedPath))
  let names ← IO.ofExcept (expected.getObj?)
  let mut failures := 0
  for ⟨name, want⟩ in names.toArray do
    let j ← IO.ofExcept (Json.parse (← IO.FS.readFile (System.FilePath.mk dir / s!"{name}.json")))
    let msgs ← IO.ofExcept (do
      checkKeys j ["description", "messages"]
      (← j.getObjValAs? (Array Json) "messages").toList.mapM parseMsg)
    let out := replay msgs
    let got := out.toJson
    let detail := match out.firstDivergence with
      | some d => s!" (message {d.index}, id {d.id}: claimed {d.claimed}, model {d.model})"
      | none => ""
    if got == want then
      IO.println s!"ok   {name}{detail}"
    else
      failures := failures + 1
      IO.println s!"FAIL {name}: expected {want.compress}, got {got.compress}{detail}"
  for entry in ← System.FilePath.readDir dir do
    if entry.path.extension == some "json" then
      let stem := entry.path.fileStem.getD ""
      if (names.get? stem).isNone then
        failures := failures + 1
        IO.println s!"FAIL {stem}: fixture has no expected entry"
  IO.println s!"{names.size} fixtures, {failures} failures"
  return if failures == 0 then 0 else 1

private def parseRuntimeTraceFile (path : System.FilePath) :
    IO (List Runtime.TaskId × Nat × List Runtime.TraceEvent) := do
  let j ← IO.ofExcept (Json.parse (← IO.FS.readFile path))
  IO.ofExcept (do
    Runtime.checkRuntimeKeys j ["description", "tasks", "budget", "events"]
    let tasks ← (← j.getObjValAs? (Array Nat) "tasks").toList |> pure
    let budget ← j.getObjValAs? Nat "budget"
    let events ← (← j.getObjValAs? (Array Json) "events").toList.mapM Runtime.parseTraceEvent
    pure (tasks, budget, events))

private def runRuntimeSuite (dir expectedPath : String) : IO UInt32 := do
  let expected ← IO.ofExcept (Json.parse (← IO.FS.readFile expectedPath))
  let names ← IO.ofExcept (expected.getObj?)
  let mut failures := 0
  for ⟨name, want⟩ in names.toArray do
    let (tasks, budget, events) ← parseRuntimeTraceFile (System.FilePath.mk dir / s!"{name}.json")
    let out := Runtime.replayRuntime tasks budget events
    let got := out.toJson
    let detail := match out.firstDivergence with
      | some d => s!" (event {d.index}: claimed {d.claimed}, model {d.model})"
      | none => ""
    if got == want then
      IO.println s!"ok   {name}{detail}"
    else
      failures := failures + 1
      IO.println s!"FAIL {name}: expected {want.compress}, got {got.compress}{detail}"
  for entry in ← System.FilePath.readDir dir do
    if entry.path.extension == some "json" then
      let stem := entry.path.fileStem.getD ""
      if (names.get? stem).isNone then
        failures := failures + 1
        IO.println s!"FAIL {stem}: fixture has no expected entry"
  IO.println s!"{names.size} runtime fixtures, {failures} failures"
  return if failures == 0 then 0 else 1

private def runRuntimeSingle (tracePath : String) : IO UInt32 := do
  let (tasks, budget, events) ← parseRuntimeTraceFile (System.FilePath.mk tracePath)
  let out := Runtime.replayRuntime tasks budget events
  IO.println out.toJson.compress
  match out.firstDivergence with
  | none => return 0
  | some d =>
    IO.eprintln s!"divergence at event {d.index}: claimed {d.claimed}, model {d.model}"
    return 1

/--
Usage:
  chaldea-trace <fixtures-dir> <expected.json>
  chaldea-trace --runtime <runtime-fixtures-dir> <expected-runtime.json>
  chaldea-trace --runtime-single <trace.json>
-/
def main (args : List String) : IO UInt32 := do
  match args with
  | ["--runtime", dir, expectedPath] => runRuntimeSuite dir expectedPath
  | ["--runtime-single", tracePath] => runRuntimeSingle tracePath
  | [dir, expectedPath] => runCoordinatorSuite dir expectedPath
  | _ =>
    IO.eprintln "usage: chaldea-trace <fixtures-dir> <expected.json> | --runtime <dir> <expected.json> | --runtime-single <trace.json>"
    return 2
