import ChaldeaFormal.Trace

open Lean Chaldea

/-- `chaldea-trace <fixtures-dir> <expected.json>`: replay every fixture named in the expected
file and exit nonzero on any mismatch or on a fixture file the expected file does not name. -/
def main (args : List String) : IO UInt32 := do
  let [dir, expectedPath] := args
    | IO.eprintln "usage: chaldea-trace <fixtures-dir> <expected.json>"; return 2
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
