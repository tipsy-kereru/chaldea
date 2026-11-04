# Caldea Workflow · 칼데아 워크플로우

**`caldea:run`은 작업을 끝까지 조율하고, `caldea:route <질의>`는 필요한 스킬을 골라 실행합니다.** 기존 “칼데아 워크플로우로 작업을 진행해”도 `caldea:run`으로 연결합니다.

패키지 버전 **0.4.0**, 릴리스 태그 **`v0.4.0`**. [VERSION](VERSION)과 [변경 이력](CHANGELOG.md)이 정본입니다. Caldea는 에이전트가 읽고 수행하는 스킬 패키지이며 독립 실행 데몬·Slack 봇·자동 병합 서비스가 아닙니다. 배포와 대상 설치·하네스 로드는 별도 작업입니다. 기존 마일스톤 상태 전이·프로젝트 권한·DoD·읽기 전용 리뷰·첫 판정 포함 최대 3라운드·동일 revision 최종 PASS를 유지합니다.

프로젝트 최초 구성과 기존 설치의 버전 비교·갱신은 모두 [`caldea:init`](skills/init/SKILL.md)으로 요청합니다. [버전별 처리 기준](#init-버전-비교와-갱신)에 따라 필요한 작업만 실행하고 기존 AGENTS 규칙·실제 하네스·스킬 경로를 보존합니다.

## 바로 호출하기

```text
caldea:init 이 프로젝트의 칼데아 버전을 비교하고 필요하면 갱신해줘. 기존 AGENTS 규칙과 스킬 경로는 유지해줘.
caldea:init 버전 비교만 해줘. 설치·갱신·파일 변경은 하지 마.
caldea:run 승인된 로그인 오류 수정 마일스톤을 개발·검증·리뷰까지 진행해.
caldea:route 결제 재시도 중 중복 청구가 발생하는 원인을 조사만 해줘.
caldea:route 이 PR의 보안 경계를 검토해줘. 파일은 수정하지 마.
caldea:review 현재 변경을 프로젝트 기준과 실제 실행 증거로 검토해줘.
```

| 환경 | 호출과 발견 |
|---|---|
| Claude Code 플러그인 | 플러그인 이름 `caldea` + 스킬 `run` → `/caldea:run`; `/caldea:route <질의>` 및 모든 leaf도 동일 |
| Cursor 플러그인 | `.cursor-plugin/plugin.json`이 `skills/`를 등록. 실제 명령 메뉴·모드의 이름은 설치한 Cursor에서 확인 |
| OMP·Codex·기타 Agent Skills 하네스 | 설치된 `caldea-run`, `caldea-route` 등을 발견하고 읽음. `caldea:run` 같은 자연어는 AGENTS 관리 블록이 해당 스킬로 해석. 콜론 slash 명령이 자동 생긴다고 주장하지 않음 |

플러그인과 portable 스킬은 같은 원본을 사용합니다. 같은 하네스에 중복 활성화하지 않습니다. 패키지 설치기는 플러그인·MCP·훅·전역 설정을 자동 설치하지 않습니다. [설치·플러그인 로드](docs/install.md#호출-방식과-플러그인-로드)를 참고하세요.

## 19개 스킬

| 호출 | 역할 |
|---|---|
| [`caldea:run`](skills/run/SKILL.md) | 승인된 마일스톤 큐와 개발→검증→리뷰→개선 루프의 단일 소유자 |
| [`caldea:route`](skills/route/SKILL.md) | 사용자·에이전트 질의를 분류하고 선택한 스킬을 읽어 실행 |
| [`caldea:context`](skills/context/SKILL.md) | 작업 시작·재개·종료 맥락과 기억/현재 소스 대조 |
| [`caldea:plan`](skills/plan/SKILL.md) | 범위·데이터 구조·의존성·실행 가능한 DoD 확정 |
| [`caldea:investigate`](skills/investigate/SKILL.md) | 변경 없이 구조·원인·이전 결정 조사 |
| [`caldea:implement`](skills/implement/SKILL.md) | 승인된 새 동작 구현과 전체 호출자 이행 |
| [`caldea:init`](skills/init/SKILL.md) | AGENTS 버전 비교·누락/구버전 갱신·기존 규칙 보존·필수 도구 준비 |
| [`caldea:debug`](skills/debug/SKILL.md) | 재현→원인→최소 수정→같은 경로 재검증 |
| [`caldea:refactor`](skills/refactor/SKILL.md) | 관측 동작을 유지하는 구조 변경 |
| [`caldea:verify`](skills/verify/SKILL.md) | 실제 기능 실행·Feature Map·기계 검증·revision 증거 |
| [`caldea:review`](skills/review/SKILL.md) | 프로젝트 결함 기준에 따른 읽기 전용 독립 리뷰 |
| [`caldea:security-review`](skills/security-review/SKILL.md) | 신뢰 경계·설치기·권한·CI 변경의 조건부 보안 검토 |
| [`caldea:review-triage`](skills/review-triage/SKILL.md) | finding별 수정·오탐·의도·승인 이관 근거와 재리뷰 범위 |
| [`caldea:ci-gate`](skills/ci-gate/SKILL.md) | 필수 검사 실패·누락·오래된 revision 차단 확인 |
| [`caldea:risk`](skills/risk/SKILL.md) | 변경 내용에 따른 위험도·필요한 사람 승인 판정 |
| [`caldea:recovery`](skills/recovery/SKILL.md) | 배포 관측·중단/복구 조건·책임자·복구 검증 |
| [`caldea:review-eval`](skills/review-eval/SKILL.md) | 실제 놓친 결함·오탐·정상 사례의 분리된 평가 |
| [`caldea:respond`](skills/respond/SKILL.md) | 이해하기 쉬운 응답, 사용자 형식·일반 모드 우선 |
| [`caldea:update`](skills/update/SKILL.md) | 읽기 전용 버전 조회 또는 명시 승인된 설치 갱신 |

## run과 route의 차이

`route`는 추천만 반환하지 않고 선택한 스킬을 실행합니다. 조사만 요청하면 `investigate`, 리뷰만 요청하면 `review`, 전체 개발 사이클이면 `run`을 선택합니다. 이미 실행 중인 작업에서는 기존 `run/task/dispatch/role/round/revision/권한/DoD`를 계승합니다. 질의 문자열·하위 에이전트·기억 문구로 권한을 올리거나 새 코디네이터·라운드를 만들지 않습니다.

`run`은 `context`와 `plan`으로 작업을 고정한 뒤 필요한 구현 스킬·`verify`·`review`·`review-triage`를 연결합니다. 보안 검토는 신뢰 경계 변경에만 적용하며 `risk`·`ci-gate`·`recovery`로 승인과 완료 증거를 확인합니다. 로컬 구현만 승인되었으면 commit/PR/merge를 만들지 않고 로컬 검증·리뷰 결과로 보고합니다. 프로젝트 DoD가 PR/병합을 요구하면 해당 권한·증거 없이는 전체 완료가 아닙니다. [실행 계약](skills/run/SKILL.md)과 [운영 매뉴얼](docs/workflow.md)이 상세 기준입니다.

## 설치

**Portable 설치기 필수:** Bash 3.2+, Python 3.9+, 기존 대상 프로젝트. Git·원격 접근은 태그 checkout과 commit/PR 작업에 필요합니다. Native 플러그인은 해당 하네스의 지원 기능과 선택한 설치 방식의 요구 도구를 확인합니다. 비공개 저장소는 기존 승인된 SSH 또는 인증 HTTPS를 사용하고 키·토큰을 열람하지 않습니다.

배포된 버전은 [설치 지침](docs/install.md#0-버전-고정-설치갱신)에 따라 원격 안정 태그를 확인해 고정 checkout에서 설치합니다. **0.4.0 소스가 있다는 사실은 `v0.4.0` 원격 태그가 있다는 증거가 아닙니다.** 아래는 현재 checkout의 **portable 격리 설치 전용** 예입니다.

```bash
bash install.sh --version
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

기본 위치는 `~/.agents/skills/`, `--target claude`는 `~/.claude/skills/`입니다. 두 경우 모두 `caldea-<name>/SKILL.md` 19개와 `caldea-respond/LICENSE`를 설치하고 프로젝트 AGENTS의 Caldea 마커만 병합합니다. 같은 경로의 관리된 `caldea-update`는 갱신하며, 관리된 구 `milestone-loop`·`i-have-adhd`의 알려진 파일은 백업 후 제거합니다. 비관리 동명 구 스킬·사용자 추가 파일·마커 밖 규칙은 보존합니다. 새 목적지의 비관리 충돌·symlink는 거부합니다.

`--check`는 읽기 전용입니다. 일치 `0`, 누락/드리프트/남은 관리 구 파일 `1`, 입력·소유권·경로 충돌 `2`. 재설치는 같은 bytes/mtime을 유지합니다. 실제 하네스의 스킬 발견과 버전 확인은 파일 검사와 별도이며 다른 프로젝트/홈 설치는 명시 요청 없이 갱신하지 않습니다.

## init 버전 비교와 갱신

AGENTS의 **Caldea 관리 블록 안**에 현재 적용한 패키지의 버전을 독립된 한 줄로 기록합니다.

```text
Caldea 버전: 0.4.0
```

위 값은 현재 source의 예입니다. 대상은 명시 태그·승인된 로컬 source가 우선하며, 지정이 없으면 원격 안정 태그를 숫자 SemVer로 선택합니다. 이후에는 0.4.0을 고정해서 쓰지 않고 실제 선택 source의 VERSION을 기록합니다.

| AGENTS 선언과 선택 대상 비교 | init의 처리 |
|---|---|
| 선언 없음 | **구버전(버전 미기록)**으로 판정하고 실제 설치 상태를 확인해 필요한 설치/갱신 |
| 선언이 낮음 | 같은 프로젝트·하네스·스킬 루트에서 상향 갱신 |
| 선언이 같음 | 일치 확인 후 재설치 생략; 필요한 marker 정규화·드리프트만 보완 |
| 선언이 높음 | 자동 downgrade하지 않고 선택 근거·실제 설치 상태 확인 |

기존 `패키지 버전:`·`패키지 소스 버전:`도 이행 입력으로 읽습니다. 다른 앱 버전이나 URL의 태그는 선언으로 쓰지 않습니다. 선언이 없어도 **실제 스킬/플러그인 metadata가 더 새 버전이면 덮어쓰지 않습니다.**

`init`이 같은 task에서 `update` 절차까지 실행하므로 별도 재호출은 필요 없습니다. **“비교만” 요청은 읽기 전용**이며 AGENTS 정규화·설치·갱신을 하지 않습니다. 파일 갱신과 실제 하네스의 새 버전 발견/로드는 별도 확인합니다. [상세 설치·갱신 절차](docs/install.md#0-버전-고정-설치갱신)를 따르세요.

## 가져온 것과 제외한 것

[pstack](https://github.com/cursor/plugins/tree/bb68f2365eceafa0cb2d253112f675acf5f144cc/pstack)의 작업 유형별 분기, 필요할 때만 읽는 leaf, 플러그인 namespace, 실제 실행 증명을 Caldea 계약으로 재작성했습니다. 모델 고정·상시 다중 판정자·자동 외부 발송·무승인 shipping은 가져오지 않았습니다. 속도·비용·결함 감소의 수치 개선은 아직 측정하지 않았습니다.

리뷰 권장사항은 프로젝트 결함 기준, 안정적인 finding 처리 기록, `Testing / Risk / How to revert`, 조건부 보안, 필수 CI, 위험별 사람 승인, 배포 복구와 실제 사고 기반 Eval로 반영했습니다. 저장소의 [CI 소스](.github/workflows/verify.yml)는 기존 패키지 검사를 실행하지만, 브랜치 보호·필수 체크 설정과 실제 병합 차단은 별도 승인·원격 검증 대상입니다. 대상 프로젝트의 REVIEW·CI·CODEOWNERS·브랜치 설정을 설치기가 덮어쓰지 않습니다.

## 문서와 검증

- [설치 지침](docs/install.md): 고정 태그, 플러그인/portable 선택, 실제 로드 증거, 외부 연동.
- [운영 매뉴얼](docs/workflow.md) · [프로젝트 템플릿](templates/AGENTS.md): 역할·상태 전이·보고·리뷰 기준.
- [결정 기록](docs/DECISIONS.md) · [검증 기록](docs/VERIFICATION.md): 채택 근거와 실행/미검증 범위.
- [로드맵](docs/ROADMAP.md) · [연구 종합](docs/00-research.md): 신뢰 단계와 원 자료.

```bash
bash -n install.sh
python3 scripts/verify.py
python3 scripts/test_install.py
```

검증기는 스킬·버전·플러그인 metadata·패키지 상대 링크·Bash·diff 공백·시딩 원문 SHA-256을 확인합니다. 설치 검사는 격리 경로에서 이행·백업·멱등·읽기 전용·충돌 경계를 실행합니다. 패키지 PASS를 native namespace 호출·실제 Orca 루프·CI 병합 차단·Slack·외부 기억 서버 성공으로 확대 해석하지 않습니다.
