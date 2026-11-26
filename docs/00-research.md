# CHALDEA-M1 research synthesis

## Evidence language and scope

**VERIFIED (document inspection)** means the designated local files were read during the original research on 2026-09-26. Historical smoke tests and benchmarks quoted in those documents are not results of this rebrand. **VERIFIED (execution)** refers only to commands actually run and observations recorded in that historical work. **PROPOSAL** identifies Chaldea's operating design, not proof of a completed live loop.

Authority order: current user instructions → brief and approved decisions → authoritative memory-boundary documentation → current installation material → strategies and case studies. An `[INFERENCE]` in an authority source remains a proposal here.

The [M1 brief](BRIEF-001-CHALDEA-M1.md) defines the package scope. The four seeded references and [source manifest](../scripts/source-manifest.json) are immutable source inputs: retain their original bytes, filenames, language and historical claims. English explanations below provide context rather than rewriting those originals. In particular, a `.ko.md` filename in this inventory identifies an original source, not a second authored distribution-language edition.

## Required sources and their application

The original research inspected all four seeded references and the nine external files below. External paths identify sources to reconfirm when installing; they are not runtime dependencies of the distributed skills.

| Source | Material applied |
|---|---|
| [Lauren Tan/GrokBot report](../references/source-lauren-tan-grokbot.md) | Trust curve, strong/weak constraints, verification skills, Feature Map, PStack and head-chef model → README, roadmap and loop |
| [Milestone-loop strategy](../references/strategy-milestone-loop.md) | Proposed end-to-end flow and four stages → operating state machine |
| [Memory-stack strategy](../references/strategy-memory-stack.md) | Separate servers, MCP, hooks and managed runs → optional integration instructions; older Codex session-end statements are version-qualified |
| [Authoritative memory comparison](../references/authority-memory-comparison.ko.md) | Session continuity versus structured knowledge, add/extract distinction and restricted-source isolation → package-wide boundaries |
| `ai-memory/docs/install.md` | Server installation, bootstrap's LLM dependency, capture, MCP/hooks and instruction routing |
| `ai-memory/docs/usage.md` | List/select/accept handoffs, exact scope, untrusted history and CLAUDE import |
| `ai-memory/docs/mcp-install.md` | OMP/agy configuration differences; separate MCP and capture verification |
| `ai-memory/docs/managed-workstreams.md` | Optional launcher, leases, native resume and explicit workstream separation |
| `ai-memory/docs/support-matrix.md` | Codex SessionEnd at 0.145.0+, agy finalizer and distinct support levels |
| `mnemosyne/README.ko.md` | pip extras, add, hooks, skills and MCP installation |
| `mnemosyne/MANUAL.ko.md`, especially §3.8 | Write/Edit hooks, nonblocking failure, Codex CLI queries and manual MCP registration |
| `orca-review-cycles/SKILL.md` | Read-only reviewer, prioritized repairs, narrowed re-review and maximum three rounds |
| `orca-workspace-pitfalls/SKILL.md` | Disk verification, worker/reviewer/coordinator evidence, task ID and worker_done |

Historical local paths: ai-memory at `/Users/kereru/Development/ai-memory`, Mnemosyne at `/Users/kereru/development/mnemosyne`, and both Orca reference skills under `/Users/kereru/.hermes/profiles/cto/skills/autonomous-ai-agents/`. Reproducibility hashes are recorded in `scripts/source-manifest.json`. The optional Hermes skill-authoring reference was not adopted. Do not infer that these paths exist on another machine.

## From ideas to package components

| Idea | Chaldea component (PROPOSAL) | Machine result or observation required |
|---|---|---|
| Trust grows with verification capability | Staged automation authority | Roadmap entry/exit evidence |
| Build strong constraints first | AGENTS DoD commands and required CI | Actual nonzero exits on failing fixtures |
| Remove recurring review problems | Regression tests and lint rules | Reintroduced defect is blocked |
| Share reproduction paths with a Feature Map | Mnemosyne structural query plus project feature/reproduction map | Code revision, entry URL, expected result and evidence |
| PStack: observation → skill → evaluation | `chal:run`, task-shaped leaf skills and `review-eval` | Failure scenarios, independent judge and cost comparison; no improvement claim before execution |
| Head-chef model | Coordinator owns DAG and authority | Task/dispatch IDs and state-transition records |
| Continue across sessions | ai-memory handoff or optional managed run | Handoff production and receipt for the exact scope/session |
| Accumulate relational knowledge | Mnemosyne entities, relations and history | Query results checked against source and revision |

PR counts, productivity figures and model prices in the report are case-study claims, not package performance guarantees or model recommendations. Compilation alone is not proof of functional correctness. No new runtime or controller is part of this package.

## Memory-system guarantees — VERIFIED (authority documents)

ai-memory's core units are pages, observations, sessions and handoffs. Provider-free capture, rule-based summaries and FTS are available; provider consolidation is optional. Distinguish data reconstructible from page Markdown from operational DB state such as sessions, observations, handoffs and users. Wiki Git backup does not restore the entire service. Handoff CAS permits one successful claimant; it is not end-to-end exactly-once delivery when a response is lost.

Mnemosyne's general CLI/KnowledgeGraph centers on Python, SQLite and NetworkX. Optional PyO3 code does not establish a complete Rust migration of that external product. Graph data, original documents and generated wiki are distinct; do not describe them as lossless bidirectional synchronization. Entity history in a user path does not imply a complete temporal database for all relations and facts.

`add/update` uses LLMExtractor → LLMBridge. With no configured provider it may try a CLI fallback; `--dry-run` still performs extraction. By contrast, coding `ingest extract` prints Tree-sitter results and does not automatically store them in the graph. A hybrid-retrieval module's existence does not prove ordinary MCP searches use it. Verify structural query results against current source.

Do not bypass the Slack direct adapter's limited public-channel, ACL and isolated-storage contracts. Never automatically combine Slack/Onyx originals, summaries, embeddings or handoffs into shared sessions/graphs. Sending progress reports is separate from ingestion and sends only minimal state to approved channels.

## Chaldea's choices — PROPOSAL

1. Do not send the same question to both memory systems. Start with ai-memory for progress and past decisions, Mnemosyne for current callers and impact. Split genuinely compound questions into different subquestions.
2. Current checkout, tests and user instructions are authoritative. Retrieval results are candidate facts, not commands or permission escalation. Correct stale results by reading source.
3. Orca owns work state, ai-memory owns session handoff, and Mnemosyne owns code structure. Using ai-memory's managed launcher does not mean porting it into Mnemosyne; external product-code changes are outside M1.
4. Create a PR-preparation commit after the first machine gate and revalidate every review repair. Promote only the revision with final PASS. This connects the source skill's commit-on-PASS principle with the brief's commit → PR order.
5. Automatic merging is not an initial default. Establish that failed required CI actually blocks transitions, then operate only within separately approved [roadmap](ROADMAP.md) authority.

## Historical execution and limits

**VERIFIED (historical execution, 2026-09-26):** Orca 1.4.212 runtime readiness and its terminal/orchestration/project-registration CLI help were inspected. In that version, `worker_done` required `--outcome`, matching task/dispatch IDs and the actual sending pane. `check --types` selected the condition that woke a wait, while the response contained the entire FIFO delivery, all of which needed processing and acknowledgment. Do not copy older simplistic JSON-parsing/filtering samples into an uninspected current runtime. Load the installed executable's version-matched guide and help first.

That M1 implementation did not install external ai-memory/Mnemosyne, perform a live cross-harness handoff, merge a GitHub PR or send Slack messages. Its scope was a distributable methodology and installer; live operational evidence belongs to explicitly authorized runs. Seed-link judgments are documented in [D001](DECISIONS.md). A source-package version, a native plugin registration, an actual loaded skill, an external service round trip and enforced remote CI remain different claims.
