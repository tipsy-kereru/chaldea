# 하네스에게 내리는 설치 지침

프로젝트 구성·버전 비교·필요한 갱신은 [`caldea:init`](../skills/init/SKILL.md), 갱신 단계의 실행과 단독 버전 조회는 [`caldea:update`](../skills/update/SKILL.md)를 사용한다. **현재 소스 버전은 0.4.0이며 원격 `v0.4.0` 게시나 대상 설치·로드 완료를 뜻하지 않는다.** 기존 프로젝트의 권한·DoD·사용자 파일과 외부 연동을 보존한다.

## 0. 버전 고정 설치·갱신

[VERSION](../VERSION)이 정본이다. 배포 태그는 `v<VERSION>`이며 [변경 이력](../CHANGELOG.md)을 함께 읽는다. 설치기의 버전 출력, 모든 스킬 metadata, 플러그인 metadata와 대상 AGENTS 마커를 대조한다. 아래 고정 checkout의 버전별 지침이 우선하며 `main`을 안정 릴리스로 대신 쓰지 않는다.

AGENTS의 **Caldea 관리 블록 내부**에 `Caldea 버전: X.Y.Z`를 독립된 한 줄로 기록한다. 이 source의 설치 결과는 `Caldea 버전: 0.4.0`이며 앞으로는 실제 선택한 source VERSION이 기준이다. 구 `패키지 버전:`/`패키지 소스 버전:` 선언도 이행 입력으로 읽고 다른 앱 버전·URL/예시 숫자는 사용하지 않는다. 선언이 없으면 **구버전(버전 미기록)**으로 간주한다. 깨진 marker·잘못된/중복 버전은 누락과 구분한다.

`caldea:init`은 명시 태그·승인된 로컬 source를 우선하고, 지정이 없으면 원격 안정 태그를 숫자 SemVer로 선택해 대상 VERSION을 확정한다. 필요한 갱신은 같은 task의 update 절차로 실행하며 사용자에게 별도 재호출을 요구하지 않는다.

| AGENTS 선언과 대상 VERSION | 처리 |
|---|---|
| 선언 누락 | 구버전(버전 미기록). 실제 설치 상태 확인 후 필요한 설치/갱신 |
| 선언 < 대상 | 같은 프로젝트·하네스·실제 스킬 루트로 상향 갱신 |
| 선언 = 대상 | 방식별 일치 확인 후 재설치 생략, marker/드리프트만 필요한 만큼 보완 |
| 선언 > 대상 | 자동 downgrade 차단, 실제 설치 상태와 대상 선택 근거 확인 |

선언 누락만으로 더 새 실제 metadata를 덮어쓰지 않는다. **비교만·설치 금지 요청은 marker 정규화까지 포함해 쓰기 금지**다. source 구현·문서 수정 요청도 대상 설치 갱신 승인이 아니다.

### 새 설치 또는 명시적으로 요청된 기존 패키지 갱신

1. 실제 프로젝트·하네스·스킬 루트·기존 사용자 지정 `--skills-dir`·공유 홈 영향을 확인한다. 버전·상태 조회는 읽기 전용이다. 패키지 소스 개발·버전업·배포 요청은 대상/홈 설치 갱신 승인이 아니다.
2. 정확한 태그를 지정했으면 그것을 사용한다. 없으면 승인된 Git remote의 `git ls-remote --tags --refs`에서 `vMAJOR.MINOR.PATCH` 안정 태그만 골라 세 정수를 비교한다. prerelease·날짜·사전순·설치 metadata로 최신을 추측하지 않는다.
3. 기존 수정 checkout을 덮어쓰지 않고 선택 태그를 새 경로에 clone한다. 기존 SSH 또는 승인된 인증 HTTPS만 사용하며 키·토큰을 열람하지 않는다. 비공개 저장소의 웹 reader가 실패하면 인증된 checkout 문서를 읽는다. host key 검사·인증·저장소 공개 범위를 우회/변경하지 않는다.
4. 새 checkout의 VERSION·선택 태그가 가리키는 commit·HEAD·`docs/install.md`·CHANGELOG를 확인한다. **Portable만** 설치기 출력과 동일 인자의 쓰기 전후 `--check`를 요구한다. **Native-only는** [init의 native 절차](../skills/init/SKILL.md)에 따라 고정 plugin identity·승인된 등록·native 경로의 AGENTS 병합과 실제 발견/호출을 확인하고 portable 설치기를 실행하지 않는다. 두 방식 모두 자동 다운그레이드·파괴적 복구는 하지 않는다.

다음 명령 묶음은 **portable 설치/갱신 전용**이다. native-only는 이 묶음으로 두 번째 portable 설치나 portable marker를 만들지 않는다.

```bash
# selected-tag와 unused-checkout은 실제 조회/선택한 값으로 치환한다.
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/caldea-workflow.git <unused-checkout>
# 이후 cwd: <unused-checkout>
bash install.sh --version
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
# 명시적으로 승인된 설치/갱신만:
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

선택 태그와 VERSION이 맞지 않으면 쓰지 않는다. `--check` exit 0은 내용 일치로 강제 재설치가 필요 없다. exit 1은 누락·드리프트·남은 관리 구 파일이며 조회만으로 수리되지 않는다. exit 2는 입력·경로·소유권 충돌로 override하지 않는다. 원격 태그가 아직 없는 개발 소스는 승인된 로컬 checkout에서 격리 검증할 수 있지만 배포 태그 설치로 보고하지 않는다.

설치기는 [스킬 목록](../skills/catalog.json)의 19개 원본을 `caldea-<name>/SKILL.md`로 설치한다. portable frontmatter의 `name`과 스킬 간 상대 링크를 해당 경로에 맞추며 `caldea-respond/LICENSE`를 동봉한다. AGENTS는 Caldea 마커 안만 바꾸고 밖의 기존 bytes·다른 관리 마커·권한·DoD를 보존한다. 변경되는 기존 파일은 `.bak-<UTC시각>-<고유값>`으로 백업하며 동일 재설치는 bytes/mtime을 유지한다.

구 설치 이행: 관리된 `milestone-loop/SKILL.md`와 `i-have-adhd/SKILL.md`·`LICENSE`만 백업 후 제거하고 `caldea-run`·`caldea-respond`로 옮긴다. `caldea-update`는 새 portable 이름과 같으므로 백업·갱신하고 삭제하지 않는다. 비관리 구 스킬, 사용자 추가 파일과 백업은 보존한다. 디렉터리를 재귀 삭제하지 않으며 symlink·비관리 새 목적지 충돌은 쓰기 전에 거부한다. 실제 발견 우선순위를 확인하고 남아 있는 비관리 upstream 스킬을 자동 삭제하지 않는다.

동시 변경은 프로젝트와 실제 공유 스킬 루트의 `.caldea-install.lock`을 모두 획득해 직렬화하며, 잠금 안에서 설치 스냅샷을 다시 읽는다. 다른 프로젝트의 같은 루트 설치도 진행 중이면 거부한다. 실패 복구에서 동시 변경/안전하지 않은 파일은 보존·보고하고 다른 파일 복구는 계속한다. 원래 실패와 개별 복구 실패를 함께 보고하며 남은 lock은 실제 실행 상태를 확인한 뒤 승인된 범위에서 처리한다.

설치기 자체는 remote fetch·도구 설치·MCP·훅·플러그인 등록·Orca 등록·REVIEW/CI/CODEOWNERS/브랜치 설정 변경을 수행하지 않는다. `init`은 별도 승인된 설치 범위에서 필요한 도구 설치를 실행하는 에이전트 절차이며, 이 설치기와 같은 기능으로 혼동하지 않는다.

### 호출 방식과 플러그인 로드

| 방식 | 디스크와 호출 |
|---|---|
| Portable | `--target agents`의 기본은 `~/.agents/skills/`, `--target claude`는 `~/.claude/skills/`. 실제 사용 경로는 `--skills-dir`가 우선. `caldea-run` 등 19개를 발견하고 `caldea:run` 발화를 AGENTS가 연결 |
| Claude Code 플러그인 | `.claude-plugin/plugin.json`의 이름 `caldea`와 `skills/run/SKILL.md`가 `/caldea:run`을 제공. 나머지도 `/caldea:<name>` |
| Cursor 플러그인 | `.cursor-plugin/plugin.json`이 같은 `skills/` 원본을 노출. 해당 버전 CLI/UI의 로컬 플러그인 연결·명령/모드 지원을 확인 |

Claude Code에서 승인된 로컬 checkout을 세션 한정으로 로드하는 예:

```bash
claude plugin validate /absolute/caldea-checkout
claude --plugin-dir /absolute/caldea-checkout
# 열린 세션에서:
# /caldea:route 이 프로젝트의 상태를 조사만 해줘
# /caldea:run 승인된 마일스톤을 진행해
```

실제 설치본의 `--help`와 discovery 결과를 확인한다. marketplace 등록이나 전역 plugin 설치를 암묵적으로 실행하지 않는다. Cursor에도 존재를 확인하지 않은 명령을 추측해서 적용하지 않는다. 같은 하네스의 plugin/portable 중 하나만 선택하고 중복 호출·이중 자동 적용을 피한다. **portable 설치는 모든 하네스의 콜론 slash 명령 등록을 보장하지 않는다.** 에이전트는 선택한 스킬 절대 경로를 읽고 같은 task 계약 안에서 실행할 수 있다.

### 하네스 인식과 완료 증거

선택한 하네스를 지원하는 방식으로 restart/reload하고 같은 프로젝트의 새 세션에서 **19개 모두**의 실제 발견 경로·읽은 `metadata.version`을 확인한다. 스킬 이름을 원본 파일에서 직접 읽는 것과 native 발견/명령 invocation은 별개다. portable은 프로젝트 AGENTS 버전·같은 target/skills-dir의 `--check` exit·LICENSE·백업을 기록한다. native-only는 고정 source/manifest identity·실제 plugin 경로·명령 등록/호출·동봉 LICENSE와 native 경로를 가리키는 AGENTS 관리 블록을 확인하며 portable `--check`나 이중 설치를 요구하지 않는다.

```text
project / harness / plugin-or-portable / actual skills-root
requested tag / selected tag+reason / checkout SHA / package --version
each discovered skill: logical caldea:<name> / actual path / loaded metadata.version
AGENTS marker / --check cwd+exit / LICENSE / backups
Testing / Risk / How to revert / missing integrations / native invocation result
```

모든 실제 값이 확인된 경우만 완료를 주장한다. portable 파일 검사만 가능하면 “설치 파일 일치, 실제 하네스 로드 미확인”으로 구분한다. native도 등록/호출을 확인하지 못하면 그 한계를 명시한다. `update` 자신도 교체되므로 새 본문을 다시 읽으며 이전 세션의 기억을 새 로드 증거로 쓰지 않는다. 홈 스킬은 다른 프로젝트와 공유될 수 있고 다른 프로젝트의 AGENTS는 자동 갱신되지 않는다.

## 1. 프로젝트 초기화와 사전 확인

```text
caldea:init 이 프로젝트의 칼데아 버전을 비교하고 필요하면 갱신해줘. AGENTS의 기존 규칙을 유지하고 필요한 도구도 확인·설치해줘.
caldea:init 버전 비교만 해줘. 설치·갱신·AGENTS 수정은 하지 마.
caldea:update 현재 설치 버전과 새 안정 버전이 있는지만 확인해줘. 갱신하지 마.
caldea:route 이 프로젝트에서 칼데아를 처음 사용할 준비를 해줘.
```

`init`은 기존 규칙·실제 하네스·DoD를 먼저 읽고, AGENTS 선언(없으면 구버전)·발견 metadata·선택 source VERSION을 비교해 같은 task의 초기화/갱신 여부를 정한 뒤 다음을 수행한다. 대상은 미래에도 0.4.0으로 고정하지 않으며 더 새 설치본을 자동으로 낮추지 않는다.

사용자는 구성·비교·필요한 갱신을 `init` 한 번으로 요청할 수 있다. `update`는 그 내부 갱신 단계나 단독 버전 조회/명시적 갱신에 직접 쓸 수 있다. 선언의 구버전 판정과 실제 설치 파일의 노후·드리프트는 별개이며 결과 보고에는 둘을 구분한다.

1. **환경 확인:** OS·패키지 관리자·Bash 3.2+/Python 3.9+·관련 Git·하네스 실행 파일/버전/기능을 관측한다. Orca·ai-memory·Mnemosyne·브라우저는 프로젝트에서 필수인지 구분한다. 없는 선택 도구를 모두 필수로 만들지 않는다.
2. **설치 범위 확정:** 기존 설정을 재사용하고 누락된 필수 도구만 공식 지침·고정 버전·플랫폼에 맞게 설치한다. 관측 가능한 정보는 다시 묻지 않는다. 사용자/시스템 경로, 새 MCP·훅·provider 전송·계정·전역 설정처럼 실질적인 권한/비용 선택은 한 번에 확인한다. 미응답을 승인으로 간주하지 않는다.
3. **AGENTS 병합:** portable은 확인한 checkout의 설치기로 관리 블록을 병합한다. **Native-only는** [init의 native marker 병합](../skills/init/SKILL.md)에 따라 실제 plugin-root/skills/<name>/SKILL.md와 지원되는 `/caldea:<name>`에 연결하며 portable 설치기/marker를 사용하지 않는다. 두 방식 모두 설치/병합이 성공한 실제 source VERSION을 `Caldea 버전: X.Y.Z` 한 줄로 기록한다. marker 밖 프로젝트별 정책이 부족하면 구체적인 차이를 제시하고 승인된 내용만 수정하며 기존 권한·DoD를 템플릿으로 대체하지 않는다.
4. **동작 확인:** portable은 설치/`--check`, native-only는 고정 plugin identity·등록/호출·native AGENTS 라우팅을 확인한다. 두 방식 모두 실제 하네스의 모든 스킬 발견/버전을 확인한다. 승인해 선택한 통합만 CLI 상태·연결·왕복으로 검증한다. 바이너리 존재·설정 파일·MCP 목록·실제 캡처/회수·provider 성공을 각각 구분한다.
5. **보고:** 도구별 `필수 여부 / 기존 또는 설치 / 버전 / 연결 결과 / 명령 exit / 근거 / 차단`과 AGENTS 변경 범위·백업·남은 결정을 남긴다. 필수 도구 실패는 해당 의존 작업만 BLOCKED, 선택 도구 미설치는 제한으로 보고한다.

git-less 프로젝트도 스킬·마커를 설치할 수 있다. commit/PR 루프는 Git이 필요하므로 임의 `git init`하지 않고 프로젝트 요구와 권한을 확인한다. Claude Code의 기존 CLAUDE.md 첫 줄 `@AGENTS.md` import도 보존·확인한다. 아래 외부 도구 예제는 **승인된 해당 통합을 선택한 경우에만** 적용하며 자동 기본 설치 목록이 아니다.

<!-- external-integration-reference -->

## 2. ai-memory 서버

출처는 [연구 자료 목록](00-research.md)의 로컬 `ai-memory/docs/install.md`다. 기존 바이너리가 없을 때 설치 담당 하네스는 플랫폼에 맞는 배포본을 설치한다. 문서화된 native 경로의 예:

```bash
mise use -g github:akitaonrails/ai-memory
ai-memory --version
ai-memory init
ai-memory serve --transport http --bind 127.0.0.1:49374
```

`serve`는 장기 실행 명령이다. 별도 서비스 터미널에서 실행하고 두 번째 터미널에서 `ai-memory status --json`을 확인한다. 이미 같은 포트의 정상 서비스가 있으면 두 번째 서버를 띄우지 않는다. mise가 없으면 원본 문서의 플랫폼별 release 설치법을 따르며 동명 crates.io 패키지를 설치하지 않는다. `cargo install ai-memory`는 이 프로젝트의 설치법이 아니다.

처음에는 provider 없는 capture·규칙 요약·FTS 경로로 검증할 수 있다. LLM consolidation/embedding은 별도 선택이다. 원격 서버를 사용한다면 `AI_MEMORY_SERVER_URL`을 해당 endpoint로 설정하고 인증은 운영 환경에서 주입한다. 일반 저장소 파일에 인증 값을 쓰지 않는다. 로컬 기본 주소는 `http://127.0.0.1:49374`, MCP 주소는 `/mcp`가 붙는다. 원격 접근은 원본 TLS/auth 지침을 따른다.

### 필드 노트 — 2026-09-26 degaza-v2 설치 (VERIFIED 실행)

- Homebrew가 있으면 `brew tap akitaonrails/tap && brew install akitaonrails/tap/ai-memory`가 mise보다 빠르다(2.4.0, 수 초). 설치 후 `ai-memory --version`으로 확인한다.
- macOS 상주 서버는 **launchd LaunchAgent가 정석**이다. 리포의 `packaging/launchd/com.github.akitaonrails.ai-memory.plist`를 sed 치환(`__AI_MEMORY_BIN__`, `__HOME__`)해 `~/Library/LaunchAgents/`에 놓고 `launchctl bootstrap gui/$(id -u) <plist>`로 등록한다. 로그는 `~/Library/Logs/ai-memory/`에 남는다. 검증: `launchctl print gui/$(id -u)/com.github.akitaonrails.ai-memory | grep state`(running) + `curl /mcp` → 405.
- 전용 터미널/백그라운드 셸의 `serve`는 셸 종료와 함께 죽어 캡처가 조용히 중단된다. 상주 서비스 없이 설치 완료로 보고하지 않는다.

## 3. ai-memory MCP와 훅 — 사용하는 하네스만

각 행의 두 명령을 모두 실행하고 하네스를 재시작한다. 실행 전 `--apply` 없는 출력으로 설정 대상과 병합 범위를 확인할 수 있다. 이때 인증 값이 출력되지 않도록 주의한다.

| 하네스 | MCP 등록 | lifecycle 등록 | 주의점 |
|---|---|---|---|
| OMP | `ai-memory install-mcp --client omp --apply` | `ai-memory install-hooks --agent omp --apply` | `.omp` MCP와 TypeScript extension. Pi와 홈을 공유하지 않는다. profile 사용 시 실제 profile 경로 확인 |
| Codex | `ai-memory install-mcp --client codex --apply` | `ai-memory install-hooks --agent codex --apply` | MCP와 훅을 따로 확인. 아래 종료 규칙 필수 |
| agy | `ai-memory install-mcp --client antigravity-cli --apply` | `ai-memory install-hooks --agent antigravity-cli --apply` | MCP `serverUrl`; 훅은 별도 hooks.json. invocation 0만 시작 경계 |
| Claude Code | `ai-memory install-mcp --client claude-code --apply` | `ai-memory install-hooks --agent claude-code --apply` | CLAUDE_CONFIG_DIR 재정의 확인. 필요 시 아래 session-aware bridge |

동시 Claude 세션은 서버 `[auto_scope] mode = "per_session"`와 `ai-memory install-mcp --client claude-code --session-aware --apply`를 함께 적용한다. 이 bridge는 Claude Code 전용이다. static MCP를 쓰는 OMP/Codex/agy 등은 모든 project-scoped 호출에 **정확한 workspace와 project**를 전달한다. 마지막 활성 프로젝트나 폴더명으로 추측하지 않는다. `.ai-memory.toml`에서 두 이름과 capture 제외 범위를 명시하고 원본 marker 문서의 형식을 확인한다. scope는 인증 권한의 대체물이 아니다.

훅 설정을 바꾼 뒤 Orca와 Mnemosyne의 기존 handler가 보존됐는지 확인한다. native/생성 extension과 legacy script의 capture 제외 지원은 같지 않다. `[capture] ignore_paths`를 모든 프롬프트·출력에 대한 완전한 비밀 제거로 간주하지 않는다.

### 종료 규칙 — Codex/agy 필수

현재 문서는 Codex CLI 0.145.0 이상이 SessionEnd를 지원한다고 설명한다. 과거 시딩 전략의 “Codex에는 없음”은 버전 차이다. Caldea는 브리프대로 최종 턴 이후 정확한 세션의 종료 확인을 의무화한다.

```bash
ai-memory finalize-session --agent codex --session-id <exact-session-id>
ai-memory finalize-session --agent antigravity-cli --session-id <exact-session-id>
```

실제 ID로 바꿔 실행한다. 이미 native 종료된 Codex 세션이면 종료·handoff 존재를 확인하고 중복 종료 대신 그 증거를 남긴다. `--all`은 다른 worker 세션을 닫을 수 있어 사용하지 않는다. Stop은 턴 경계다. finalizer 호출 성공만 보지 말고 해당 session summary와 handoff 생성까지 확인한다. 내용 없는 lifecycle-only 세션은 summary/handoff가 없을 수 있으므로 확인용 세션에는 비밀 없는 실제 작업을 포함한다.

### 기존 프로젝트 채택·라우팅

프로젝트 루트에서 순서대로 실행한다.

```bash
ai-memory bootstrap --dry-run
# 선택된 source와 provider 전송 범위를 확인하고 provider가 준비된 경우만:
ai-memory bootstrap
ai-memory install-instructions --target AGENTS.md
```

bootstrap은 LLM provider가 필요하고 한 번 수행하는 초기 수집이다. provider 미설정이면 bootstrap을 미실행으로 기록하고 기본 무LLM capture 검증을 계속한다. `--force`로 기존 manifest를 덮어쓰지 않는다. install-instructions는 ai-memory 전용 마커를 관리하므로 Caldea 마커와 기존 규칙이 함께 남아야 한다. ai-memory의 일반적인 proactive 질의 안내는 Caldea의 질문별 라우팅 경계와 함께 적용한다.

### 채택 시 필드 노트 — backfill·doctor·캡처 마커 (2026-09-26 VERIFIED 실행)

프로젝트 중반(하네스로 이미 작업한 이력이 있을 때) 채택이면 `bootstrap` 전에 backfill을 먼저 실행한다.

```bash
ai-memory backfill   # 기존 로컬 하네스 세션 저장소를 일괄 흡수. 1회성, 재실행은 no-op
ai-memory doctor     # 캡처 커버리지 검증: "N local → N captured"가 0이면 훅 문제
```

backfill은 LLM provider 없이 기존 codex/OMP 로컬 세션 기록을 흡수해 "설치 전 이력 공백"을 없앤다. 필드 결과: 22개 세션(5,782 이벤트) 흡수 후 doctor가 codex 16/16·omp 6/6 captured 확인. doctor는 §6 합격 판정의 표준 항목으로도 추가한다.

**캡처 마커는 선택이 아니라 필수다.** `.ai-memory.toml`이 없는 저장소는 훅이 설치돼 있어도 lifecycle 이벤트가 훅 프로세스에서 drop된다(스풀·전송 0 — 조용한 무캡처). 마커에 `workspace`, 필요 시 `project`, 그리고 `[capture] ignore_paths`(예: `**/*.env*`, `**/secrets/**`)를 명시하고 설치 후 doctor로 커버리지를 확인한다.

codex 첫 실행 시 훅마다 **"Hooks need review"** 신뢰 프롬프트가 뜬다. 'Trust all and continue' 선택 전까지 캡처는 시작되지 않으므로, 설치 보고에 이 사용자 액션을 남은 항목으로 명시한다.

## 4. Mnemosyne — pip·시딩·훅·MCP·스킬

Python 3.11 이상 가상환경에서 설치한다. 패키지 설치용 Python 요구 조건은 Caldea 설치기의 3.9와 다르다. 운영에서 재현하려면 검토한 release/commit으로 pin한다.

```bash
python3 -m venv /absolute/tools/mnemosyne-venv
/absolute/tools/mnemosyne-venv/bin/python -m pip install 'mnemosyne-kg[ingest,deterministic] @ git+https://github.com/tipsy-kereru/mnemosyne.git'
/absolute/tools/mnemosyne-venv/bin/mnemosyne --version
```

이후 `mnemosyne`은 위 가상환경의 실행 파일이 PATH에서 선택된다는 전제다. Orca의 새 셸에서도 같은 경로가 보이는지 확인한다.

```bash
cd /absolute/project
# 비밀·제한 원문을 제외한 수집 범위와 provider 경로를 확인한 뒤 실행
mnemosyne add . --domain coding
mnemosyne query --stats
mnemosyne wiki doctor
```

**add는 LLM 호출 가능 경로다.** API 키 제거·`--dry-run`은 offline 보장이 아니다. 허용되지 않은 소스가 섞여 있으면 `.` 대신 검토한 디렉터리를 선택한다. 외부 호출 없이 코드 구조만 추출하려면 `mnemosyne ingest extract <source.py> --domain coding --format json`을 사용한다. 이 출력이 graph DB에 저장됐다고 간주하지 않는다.

```bash
# 실제 사용하는 대상만 선택
mnemosyne config hook install codex
mnemosyne config hook install claude
# OMP/agy의 전용 Mnemosyne 훅은 문서화되지 않음: git 훅 또는 명시적 update
mnemosyne config hook install git
mnemosyne config hook status
mnemosyne config skill install --target agents
# Claude 전용 루트가 필요할 때:
mnemosyne config skill install
```

Write/Edit 훅은 `add <file>`을 실행한다. 셸 편집은 같은 훅을 보장하지 않으며 실패는 에이전트를 막지 않는다. 설치 상태와 실제 query/wiki 갱신을 각각 검사한다. 대규모 변경·브랜치 전환 후 승인된 소스에 `mnemosyne update`를 수행하고 상태를 다시 확인한다. 기존 handler와 git hooksPath/worktree 구성을 확인하고 무조건 `--force`를 사용하지 않는다.

`config hook install`은 **현재 디렉터리 기준** `.codex/hooks.json` 등에 기록한다. 반드시 대상 프로젝트 루트에서 실행하고 직후 파일 위치를 확인한다. 잘못 설치했으면 제거 명령은 `remove`다(`uninstall`은 존재하지 않는다). 필드에서 ai-memory 체크아웃 cwd에 잘못 설치해 정리한 사례가 있다(2026-09-26).

```bash
mnemosyne mcp install --client claude-desktop
mnemosyne mcp serve
```

`mcp install`은 구성 조각을 출력하는 도우미다. 클라이언트 등록을 완료했다고 보고하지 않는다. 실제 하네스의 stdio MCP 설정에 `command`를 Mnemosyne 절대 경로, `args`를 `["mcp", "serve"]`로 병합한다. `serve`는 하네스가 stdio 자식으로 실행하도록 하며 HTTP URL로 등록하지 않는다. Codex 전용 MCP 설치 도우미는 문서화되지 않았으므로 수동 등록하거나 CLI로 질의한다. OMP/agy도 각 하네스의 현행 MCP schema를 확인해 같은 stdio 명령을 연결한다.

## 5. Orca 프로젝트 등록과 managed run

```bash
orca skills get orca-cli
orca status --json
orca repo list --json
orca repo add --path /absolute/project --json
```

이미 등록된 저장소면 반환된 식별자를 사용한다. 프로젝트/호스트 가용성 등록이 필요한 경우 remote identity와 일치하는 ID로 실행한다.

```bash
orca project setup-existing-folder --project github:<owner>/<repo> --host local --path /absolute/project --kind git --json
orca worktree list --repo id:<returned-repo-id> --json
```

identity를 추측해 `local:<name>`으로 등록하거나 실패를 해결하려고 GitHub 저장소를 자동 생성하지 않는다. GUI/CLI가 반환한 정확한 project/repo/worktree ID를 사용한다. ai-memory는 Orca IDE 자체가 아니라 **내부 하네스**에 연결한다.

```bash
orca terminal create --worktree id:<repo-id>::<absolute-worktree-path> --title M1-worker --command 'ai-memory run --new M1-worker codex' --json
```

`ai-memory run omp`, `ai-memory run agy`, `ai-memory run claude`도 문서화된 선택이다. 동일 workstream의 동시 writer는 lease 충돌하므로 worker/reviewer에 서로 다른 이름을 주고 계속할 때 `--workstream M1-worker`를 사용한다. `run`은 선택적 native resume 기능이며 단순 handoff만 필요하면 직접 하네스를 시작할 수 있다. autowire는 실패해도 launch가 가능하므로 수동 연결 검증을 생략하지 않는다. 기본 예제에 권한 우회 플래그를 넣지 않는다.

Orca가 관리하는 codex-accounts 홈은 계정 브로커의 스테일 키로 첫 모델 요청에서 401이 발생할 수 있다([원인분석](knowledge/KN-2026-09-26-codex-401-stale-key.md)). 검증된 우회: 탭 커맨드를 `env CODEX_HOME="$HOME/.codex" codex ...`로 시작해 시스템 홈의 정상 ChatGPT 인증을 사용한다. 또한 codex TUI의 idle 프롬프트(`› Ask Codex to do anything`)가 보인 뒤에만 브리프를 전송한다 — trust 승인 직후 전송하면 입력이 codex가 아닌 zsh 셸로 흡수된다.

## 6. 설치 후 합격 판정

- `bash install.sh ... --check`: 19개 portable 스킬 bytes, `caldea-respond/LICENSE`, AGENTS 마커와 관리 구 파일 이행 상태 일치. 재시작/reload 후 모든 스킬의 실제 발견 경로·`metadata.version`과 필요한 native invocation은 별도 확인.
- `ai-memory doctor`(대상 프로젝트 루트): 최근 하네스 세션이 전부 captured인지 확인. 채택이 중반이면 backfill로 과거 이력 흡수를 선행.
- `ai-memory status --json`: 선택한 서버·scope가 정상 응답. 재시작한 하네스에서 `memory_status` 실제 호출.
- 비밀 없는 테스트 턴 전후 sessions/observations를 비교하고 정확한 세션 종료 및 다음 하네스에서 handoff 수신을 확인. static MCP는 workspace/project 명시.
- `mnemosyne config hook status`: 의도한 대상만 설치. 승인된 테스트 소스를 Write/Edit 후 CLI/MCP query로 엔티티·source 변경 확인. `mnemosyne wiki doctor`의 경고도 기록.
- Orca 터미널의 cwd·하네스·입력 시작 확인. [운영 매뉴얼](workflow.md)의 dispatch receipt와 완료 계약으로 진행.

설정 파일 존재, MCP 도구 목록, 실제 capture, 실제 recall, live provider 성공을 별도 열로 보고한다. 실패 항목을 “설치 완료”로 묶지 않는다. 복구 시 타임스탬프 백업에서 해당 변경만 되돌리고 ai-memory DB·wiki·Mnemosyne 원본/graph를 삭제하지 않는다.
