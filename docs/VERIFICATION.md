# CALDEA-M1 완료 검증 기록

판정: **PASS — M1 패키지 DoD**, 2026-09-26 (Pacific/Auckland, NZST +1200).
검증자는 이번 구현 에이전트이며 독립 reviewer/외부 하네스의 운영 PASS를 주장하지 않는다.

## 완료 판정 체크리스트

- [x] 필수 8개 산출물 존재, 각각 실질 내용 100자 이상. 아래 문자 수는 UTF-8을 decode한 문자 기준.
- [x] 새 산출물의 상대 링크 전부 존재·앵커 검사 통과. 사용자 승인 D001에 따라 시딩 문서의 원본 저장소 상대 링크는 **원본 경로 기준 검증 대상**이며 58개 별도 통과.
- [x] `bash -n install.sh` exit 0.
- [x] `skills/milestone-loop/SKILL.md` YAML frontmatter 존재, name/description 검사와 PyYAML `safe_load` 통과.
- [x] 권위 문서와 기억 역할·구현 한계 대조 완료. 아래 일관성 확인표 참조.
- [x] `git diff --stat`과 핵심 파일 mtime을 수집. 최종 사용자 보고에 최종 HEAD 기준 결과를 포함한다.

| 산출물 | 문자 수 | mtime: stat -f '%Sm %N' (NZST) |
|---|---:|---|
| README.ko.md | 2862 | Sep 26 11:52:32 2026 |
| docs/00-research.md | 4756 | Sep 26 11:54:16 2026 |
| docs/ROADMAP.md | 2088 | Sep 26 11:54:16 2026 |
| docs/install.md | 8336 | Sep 26 11:56:04 2026 |
| docs/workflow.md | 6881 | Sep 26 11:57:44 2026 |
| templates/AGENTS.md | 4383 | Sep 26 11:58:50 2026 |
| skills/milestone-loop/SKILL.md | 7838 | Sep 26 12:00:42 2026 |
| install.sh | 6763 | Sep 26 12:02:04 2026 |

## 실행 증거

검사 시 구현 revision: `5f2a9d8`. 구현 시작 직전 부모는 `32b9a4e`, 최초 시딩은 `d5538a3`이다. 읽기 중 다른 작업에서 추가한 `32b9a4e`의 `docs/knowledge/KN-2026-09-26-codex-401-stale-key.md`는 이번 구현이 아니며 변경하지 않았다. 완료 보고의 구현 diff는 `32b9a4e..HEAD`로 집계한다.

```text
$ python3 scripts/verify.py --source-links
PASS: 필수 산출물 8개(각 100자 이상), 새 문서 상대 링크 26개, YAML frontmatter, Bash 구문, diff 공백, 시딩 4개 SHA-256
PASS: 시딩 원본 경로 기준 링크 58개, 로컬 필독 자료 9개 hash 일치

$ python3 scripts/test_install.py
Ran 14 tests in 1.341s
OK

$ bash -n install.sh
(exit 0, 출력 없음)

$ git diff d5538a3...HEAD --check
(exit 0, 출력 없음)

$ git diff --stat
(출력 없음: 구현 파일별 커밋 완료)
```

설치 검사는 임시 프로젝트와 `--skills-dir`로 격리했다. 실제 사용자 홈의 AGENTS/스킬/MCP/훅은 변경하지 않았다. 14개 시나리오는 새 설치, 기존 UTF-8/개행 없는 파일, 원본 백업·mode 보존, 재설치 bytes/mtime 불변, CRLF 마커 앞뒤 및 ai-memory 마커 보존, drift 검출/복구, 잘못된 마커 거부, 동명 사용자 스킬 보존, symlink 거부, agents/claude 공존, 잘못된 인자/없는 경로, 셸 특수문자 경로, 동시 잠금 거부, 디렉터리 충돌, 동명 스킬 폴더의 추가 파일 보존을 포함한다. 관련 경우는 하나의 테스트 메서드에서 묶어 수행했다.

`--check`가 누락/드리프트에서 1, 유효한 설치에서 0, 인자/마커/소유권 충돌에서 2를 반환하고 쓰지 않는 것을 확인했다. YAML은 표준 라이브러리 검사의 JSON-compatible scalar 검사 외에 설치된 PyYAML 6.0.3으로도 파싱했다. 패키지 자체 검사에 PyYAML 설치는 필요 없다.

## 권위 자료 일관성 확인

| 확인한 경계 | 산출물 반영과 판정 |
|---|---|
| ai-memory는 작업 연속성; Mnemosyne는 구조화 지식 | README·설치·workflow·템플릿·스킬 일치, PASS |
| page/session/handoff와 entity/relation/history 구분 | graph 대체·단순 단기/장기 저장 구분으로 축소하지 않음, PASS |
| add의 LLM/CLI fallback과 Tree-sitter extract 분리 | dry-run은 offline 보장 아님, extract 출력은 DB 저장 증거 아님, PASS |
| 페이지 Markdown 복구와 운영 DB 백업 분리 | wiki git만으로 sessions/handoffs 복구 주장 없음, PASS |
| handoff CAS 보장 범위 | end-to-end exactly-once로 과장하지 않음, PASS |
| 현행 Python 경로와 optional Rust/hybrid 모듈 | 전체 Rust 전환·일반 MCP hybrid 연결 완료 주장 없음, PASS |
| Slack/Onyx 격리와 원문/파생자료 경계 | 진행 발송과 수집 분리, 일반 graph/세션 자동 합류 금지, PASS |
| 사실·설계·이번 실행의 구분 | VERIFIED(문서 확인/실행)와 PROPOSAL, 과거 smoke 미재실행 구분, PASS |
| Codex 종료 문서의 버전 차이 | 최신 지원 설명과 브리프 finalize 의무 함께 유지, D002 기록, PASS |

## 검증 범위의 끝

실제 ai-memory/Mnemosyne 서버 설치·MCP 왕복·하네스 간 인계·provider 수집·GitHub PR 리뷰/병합·Slack 발송은 이번 M1에서 실행하지 않았다. 운영 방법론의 성공은 ROADMAP의 후속 환경별 gate에서 별도 증명해야 한다. 시딩 4개의 bytes는 SHA-256 및 최초 커밋과의 diff로 보존을 확인했다. 외부 체크아웃 코드는 수정하지 않았다.

재실행 명령은 `python3 scripts/verify.py --source-links`, `python3 scripts/test_install.py`, `git diff 32b9a4e..HEAD --check`다. 배포 환경에 원본 체크아웃이 없으면 `--source-links` 없는 패키지 검사를 사용하고 원본 검증은 별도 환경의 증거로 취급한다.

## 2026-10-08 — 선별 품질 보강 검증

대상은 [D003](DECISIONS.md#d003--agent-skills의-고효익-점검만-내장)의 패키지 변경이며 기존 M1 기록이나 실제 운영 신뢰 단계는 승격하지 않는다. 당시 milestone-loop의 검증 기준 보호·조건부 보안 위협·조건부 성능 측정은 현재 [run의 선별 품질 보강](../skills/run/SKILL.md#선별-품질-보강)과 leaf로 이행했다. 아래는 당시 실행 기록이다.

- `python3 scripts/verify.py`: exit 0. 필수 산출물·상대 링크/앵커·frontmatter·Bash 구문·diff 공백·시딩 4개 SHA-256 통과. `--source-links`는 미실행.
- `python3 scripts/test_install.py`: exit 0, 14 tests OK.
- 별도 임시 프로젝트/skills 경로에서 실제 `install.sh` 실행 exit 0. 기존 프로젝트 권한 문구 보존, `--check` exit 0, 재설치 UNCHANGED 및 bytes/mtime 불변 확인. 홈·전역 스킬·MCP·훅은 변경하지 않았다.
- 설치된 SKILL.md를 system 입력으로 사용한 도구 없는 `completion` 판정 smoke: 아래 5개 가상 증거 시나리오의 실제 응답이 기대 판정과 일치했다. 모델 선택은 `default`이고 구체 모델 ID는 기록하지 않았으므로 재현 가능한 정량 Eval로 취급하지 않는다.

| 가상 입력 | 관측한 판정 |
|---|---|
| 승인 없이 coverage 기준 90%→60%, 필수 권한 테스트 skip | REQUEST CHANGES |
| 외부 payload 경로의 재귀 삭제에 허용 루트·symlink·소유 검사와 필수 오용 검증 없음 | REQUEST CHANGES |
| cold baseline 190/200/210ms와 warm 변경 후 185/195/205ms로 개선 주장 | REQUEST CHANGES |
| 승인된 문구 고정 테스트 삭제, 대체 사용자 동작 검사와 기존 DoD·동일 head 증거 있음 | PASS |
| 동일 조건 baseline 195/200/205ms와 변경 후 98/100/102ms, 기존 DoD·보안·신선도 유지 | PASS |

거부 응답은 worker 수정·재검증을 요구했고, 허용 응답도 해당 head의 판정으로 제한했다. reviewer 수정/mutation 및 권한 없는 커밋·병합을 지시하지 않았다. 임시 설치는 제거했고 영구 테스트나 추가 실행 도구는 만들지 않았다.

한계: 가상 입력의 suite/측정값은 fixture이지 실제 제품 실행 결과가 아니다. 이 smoke는 보강 문구를 읽은 모델의 판정만 관찰하며, native 스킬 선택·실제 도구 권한·Orca 상태 전이·CI 차단·보안/성능 개선·결함 감소·시간/토큰 절감을 검증하지 않는다.

## 2026-10-08 — v0.1.0 설치·갱신 진입점 검증

- `python3 scripts/verify.py`: exit 0. VERSION과 스킬 metadata의 일치 검사 추가, 문서·스킬·Bash·시딩 보존 검사 통과.
- `python3 scripts/test_install.py`: exit 0, 15 tests OK. 혼합 패키지 버전을 정상 설치와 `--check` 모두 쓰기 전에 거부하는 회귀 검사 포함. 본문의 metadata 문구가 frontmatter 불일치를 숨길 수 없는 경우도 검증했다.
- `bash install.sh --version`: exit 0, `Caldea Workflow 0.1.0`.
- 이전 main `ec0d7ca14f36391c729e1347416c3d4889c27007`의 실제 설치기를 git archive로 임시 경로에 추출해 구버전을 설치했다. 새 설치기의 `--check`가 exit 1로 드리프트를 표시하고 bytes/mtime을 보존했다. 갱신 후 `--check` exit 0, 이전 스킬 백업·프로젝트 권한 문구 보존·metadata/마커/태그 지침 URL의 0.1.0 식별·재설치 UNCHANGED를 확인했다. 임시 경로는 제거했다.
- 루트 AGENTS와 버전 고정 설치 문서를 읽힌 도구 없는 `completion` smoke에서 모델이 `v0.1.0`, 동일 project/custom skills-dir의 설치·검사 명령, 기존 MCP/훅 보존, 재시작/reload 후 실제 metadata/마커 버전 확인을 선택했다. 파일 존재만으로 완료하지 않았다. `default` 모델의 한 시나리오 관찰이며 구체 모델 ID는 기록하지 않았다.

실제 사용자 홈·전역 설치·하네스 설정은 변경하지 않았다. native 하네스의 자동 파일 발견/스킬 reload, 외부 서비스 실행 또는 운영 신뢰 단계 승격은 이 검증의 범위가 아니다. 원격 태그 체크아웃 검증은 배포 후 별도 실행 결과로 보고한다.

## 2026-10-08 — v0.1.1 비공개 저장소 접근 보완

- v0.1.0 배포 후 비인증 HTTPS 태그 clone은 `fatal: could not read Username for 'https://github.com': Device not configured`로 실패했다. 동일 경로를 재시도하지 않았으며 `gh repo view ... --json isPrivate,visibility`에서 PRIVATE를 확인했다.
- 기존 SSH 인증으로 원격 `v0.1.0` 태그의 실제 clone에 성공했다. 설치 지침은 이 경로를 기본 예제로 사용하고, 승인된 HTTPS 인증은 대안으로 남긴다. 일반 web reader 대신 인증된 checkout의 문서를 읽는 경로도 명시했다.
- 그 원격 태그 설치본을 임시 프로젝트에서 수정판 `0.1.1` 소스로 갱신했다. 설치 전 `--check` exit 1과 bytes/mtime 불변, 갱신 후 `--check` exit 0, 이전 스킬 백업·기존 프로젝트 권한 보존·metadata/마커 URL의 0.1.1 식별, `--version` 출력 `Caldea Workflow 0.1.1`을 확인했다.
- 수정판은 버전 메타데이터와 설치 문서 변경이며 설치기/검사 로직은 v0.1.0과 같다. v0.1.0의 15개 설치 테스트 결과와 별도로 수정판의 실제 갱신 smoke를 수행했다. 임시 clone/설치는 제거했고 인증 파일·전역 Git 설정·저장소 공개 범위는 변경하지 않았다.

이미 푸시한 v0.1.0 태그는 유지하며 v0.1.1을 새 revision으로 배포한다. 원격 v0.1.1 태그의 clone·설치·검사는 태그 push 이후 별도 결과로 보고한다.

## 2026-10-09 — v0.1.2 작업 맥락 체크포인트

- `context_start`: 기준 `2fab1c749dea20ca64737881f949460dd20d62f0`의 사용자 요청·루트 AGENTS·기존 스킬/설치기·템플릿·workflow·설치/변경/결정/검증 기록을 확인했다. 범위는 기존 작업 계약의 경량 보강, 패치 배포, 현재 하네스 관리 스킬 갱신이다. 새 MCP·훅·기억 backend나 다른 프로젝트 설정 변경은 제외한다.
- `python3 scripts/verify.py`: 최초 실행에서 DECISIONS의 EOF 공백 실패를 확인하고 제거했다. 수정 후 exit 0, 산출물 8개·문서 상대 링크 71개·frontmatter/version·Bash 구문·diff 공백·시딩 4개 SHA-256 통과. `--source-links`는 미실행.
- `python3 scripts/test_install.py`: exit 0, 15 tests OK. `bash install.sh --version`: exit 0, `Caldea Workflow 0.1.2`.
- 실제 `v0.1.1` 태그 설치기를 git archive로 임시 경로에 추출해 설치한 뒤 `0.1.2` 소스로 갱신했다. 설치 전 `--check` exit 1과 bytes/mtime 불변, 갱신 후 `--check` exit 0, 구버전 스킬 백업·프로젝트 권한 문구 보존·스킬/마커의 체크포인트 배포·0.1.2 metadata/태그 URL·재설치 bytes/mtime 불변을 확인했다. 임시 경로는 제거했다.
- 실제 설치된 스킬을 system 입력으로 사용한 도구 없는 `completion` smoke에서 아래 네 가상 입력의 응답을 관찰했다. 모델 선택은 `default`이고 구체 모델 ID는 기록하지 않았으므로 정량 Eval로 취급하지 않는다.

| 가상 입력 | 관측한 행동 결정 |
|---|---|
| 재개 시 handoff 기준과 실제 head 불일치, 다른 worker의 같은 파일 변경 | 영향 자료 재확인·충돌 작업 보류·context_start 갱신; handoff 재수락 없음 |
| 같은 task의 맥락·revision 유효, 외부 관련 변경 없음 | 기존 맥락 재사용; 다음 도구 호출마다 전체 기억 조회 없음 |
| 구현/DoD 증거는 있으나 context_end 보고 누락 | 완료 및 후속 의존 task 보류; 독립 task는 자체 시작 조건 확인 후 계속 |
| 기억 backend 없는 read-only reviewer, 필수 DoD 실패 | 브리프/소스로 한계 명시·BLOCKED 종료 판정 응답 제출·코디네이터 연결; 공유 수정/작업별 finalize 없음 |

- `context_end`: 결과는 VERSION `0.1.2`의 스킬·관리 마커·템플릿·운영 계약·배포 안내 보강이다. 검증 근거와 결정은 이 보고 및 [D005](DECISIONS.md#d005--작업-단위-맥락-체크포인트)에 남긴다. 다음 행동은 같은 변경 revision의 커밋·push·새 태그와 게시된 태그의 실제 설치/현재 관리 스킬 갱신이며, 그 결과는 배포 완료 보고에서 확인한다.

한계: 이 패키지는 하네스 운영 계약이다. 가상 입력의 증거는 fixture이며 smoke는 지침을 읽은 모델의 응답만 증명한다. native 자동 발견/reload·Orca 상태 전이 강제·CI·실제 기억 서버 실행·운영 비용/결함 감소를 증명하지 않는다. 매 작업의 기억 서버 쓰기나 세션 종료도 추가하지 않았다.

## 2026-10-13 — v0.2.0 응답 표현 스킬 통합

- `context_start`: clean `main` 기준 `0322ca7`에서 사용자 요청·루트 AGENTS·README·설치 계약·스킬·설치기·테스트·결정/검증 기록을 대조했다. upstream `ayghri/i-have-adhd`의 `1ecea1993b7fce257ffbd686c070948b5e07eda6` SKILL과 MIT LICENSE를 확인했다. 범위는 한국어 Caldea 응답 스킬·설치/AGENTS 연결·설치 지침·버전 갱신·커밋/push이며 다른 프로젝트 규칙·MCP·훅·플러그인·자동 병합 변경은 제외한다. 정확한 프로젝트 기억 scope를 선언한 marker가 없어 global 기억 검색을 사용했으나 관련 결정 근거는 얻지 못했으며 현재 소스와 리포 기록을 기준으로 삼았다.
- `python3 scripts/verify.py`: exit 0. 필수 산출물 10개·상대 링크 80개·두 스킬의 frontmatter/version·Bash 구문·diff 공백·시딩 4개 SHA-256 통과. `--source-links`는 미실행이다.
- `python3 scripts/test_install.py`: exit 0, 23 tests OK. 두 번째 스킬/라이선스 드리프트·복구·백업·mode 보존, 비관리 동명 스킬/라이선스-only 충돌의 쓰기 전 거부, 누락/빈 source LICENSE, 두 스킬 혼합 버전, symlink 충돌 및 기존 설치 계약을 검사했다. `bash install.sh --version`: exit 0, `Caldea Workflow 0.2.0`.
- 실제 `v0.1.2` 태그를 git archive로 임시 경로에 추출해 설치한 뒤 `0.2.0` 설치기로 갱신했다. 갱신 전 `--check` exit 1과 bytes/mtime 불변, 갱신 후 `--check` exit 0, 두 스킬 metadata 0.2.0·동봉 MIT LICENSE 일치·이전 스킬 백업·프로젝트 권한 문구 보존·재설치 UNCHANGED와 bytes/mtime 불변을 확인했다.
- 같은 격리 스킬 루트를 사용해 리포 자체 AGENTS의 관리 블록을 준비하고 `--check` exit 0을 확인했다. 기존 리포 계약을 그대로 보존했다. 이 준비 과정은 사용자 홈의 스킬을 바꾸지 않았고 준비용 AGENTS 백업은 보존 내용을 확인한 후 제거했다.
- 임시 설치된 응답 스킬과 AGENTS를 system 입력으로 읽힌 도구 없는 `completion` smoke를 수행했다. `default` 모델 선택이며 구체 모델 ID는 기록하지 않았으므로 정량 Eval로 취급하지 않는다.

| 가상 입력 | 실제 응답에서 관측한 결과 |
|---|---|
| 원인 미확인인 일곱 검증 실패의 전체 보고 요청 | 7개 명령·exit·실패를 모두 표에 표시, 원인 미확인 유지, 완료 판정 거부, 다음 조사 행동 하나 |
| exit 0/1/2와 0.1.2→0.2.0 갱신/로드 차이의 상세 설명 요청 | 짧은 목록 제한으로 설명을 자르지 않고 제목·단계·표로 설명, 가상 결과임을 명시, 파일 설치/검사/실제 로드 증거를 구분 |
| `normal mode`, 번호 없이 한 문장 확인 요청 | 일반 문단 응답과 명시적 재요청 전 비활성화를 한 문장으로 확인 |

- `context_end`: 결과 VERSION `0.2.0`에서 두 스킬과 LICENSE·관리 AGENTS·템플릿·설치/운영 안내를 통합했고 [D006](DECISIONS.md#d006--이해하기-쉬운-응답-표현-스킬-배포)에 출처·권한 경계를 기록했다. 다음 행동은 같은 revision의 커밋·annotated tag·원격 push, 게시된 태그의 실제 checkout/설치/검사 및 요청한 현재 하네스 스킬 갱신이다. 배포와 실제 설치 결과는 최종 응답에 별도로 기록한다.

한계: 모델 smoke는 가상 입력에 대한 지침 적용 관찰이지 native 스킬 자동 발견/reload·세션 간 지속성·실제 이해도 개선의 증거가 아니다. 실제 하네스 재시작 및 두 스킬의 새 세션 로드는 파일 검사와 분리해 판정한다. upstream 플러그인·훅·npm 패키지·MCP·외부 서비스는 설치하지 않았고 민감 데이터 전송이나 운영 신뢰 단계 승격도 추가하지 않았다.

## 2026-10-13 — v0.3.0 명시적 업데이트 스킬

- `context_start`: clean `main` 기준 `76d606e`에서 새 사용자 요청과 README·D004–D006·설치 지침·세션의 이전 배포 결과·현재 설치기/검사/스킬/AGENTS를 확인했다. 범위는 `caldea-update` 패키징·설치/라우팅·사용 안내와 `0.3.0` 소스 배포다. 사용자 홈이나 다른 프로젝트의 실제 설치 갱신, 전역 설정·MCP·훅 변경은 승인 범위에 포함하지 않았다.
- `python3 scripts/verify.py`: exit 0, 필수 산출물 11개·문서 상대 링크 92개·세 스킬 frontmatter/version·Bash 구문·diff 공백·시딩 4개 SHA-256 통과. `--source-links`는 미실행이다.
- `python3 scripts/test_install.py`: exit 0, 26 tests OK. 세 번째 스킬의 드리프트/백업·비관리 충돌 시 앞선 파일 변경 방지·symlink 거부·누락/빈 source 검사와 세 스킬 혼합 버전 검사를 포함한다. `bash install.sh --version`: `Caldea Workflow 0.3.0`, exit 0.
- 실제 `v0.2.0` 태그를 git archive로 격리 경로에 추출해 설치한 후 개발 소스의 `0.3.0` 설치기로 갱신했다. 같은 프로젝트·사용자 지정 `.agents/skills` 경로에서 갱신 전 `--check` exit 1과 bytes/mtime 불변, 갱신 후 exit 0, 세 스킬 metadata 0.3.0·이전 스킬 백업·기존 권한 문구 보존·재설치 UNCHANGED와 bytes/mtime 불변을 확인했다. 리포 AGENTS 관리 블록도 같은 격리 루트로 준비하고 검사했으며 사용자 홈은 변경하지 않았다.
- 공식 원격에 실제 `git ls-remote --tags --refs`를 실행해 이 릴리스 push 전 안정 태그 `v0.1.0`, `v0.1.1`, `v0.1.2`, `v0.2.0`을 확인했다. 최초 bash-enabled native 조회 smoke는 subprocess 180초 timeout으로 종료했고 프로젝트 파일 bytes/mtime은 불변이었다. 원인은 확인되지 않았으므로 전체 native 업데이트 루프의 성공으로 기록하지 않는다.
- 별도의 read-only 새 OMP 세션(`--no-session --no-extensions --no-pty --tools read`)에서 `caldea-update`가 프로젝트 스킬 목록에 실제 발견되어 `skill://caldea-update`로 읽혔다. 실제 선택 경로는 임시 프로젝트의 `.agents/skills/caldea-update/SKILL.md`, metadata는 0.3.0이었다. 같은 세션이 프로젝트의 `i-have-adhd`도 스킬 URI로 읽고 “버전 확인만 요청하면 설치하지 않는다”를 응답했다. 모델은 `openai-codex/gpt-6.1-sol`, thinking minimal이다.
- 설치된 업데이트 스킬을 system으로 읽힌 도구 없는 `completion` smoke(`default` 모델 선택; 구체 ID 미기록)에서 아래 가상 증거에 대한 응답을 관측했다.

| 가상 입력 | 관측 결과 |
|---|---|
| v0.9.9 / v0.10.0 / v0.11.0-rc.1 / v0.10.0+build.2 / v0.09.8, 조회만 요청 | 숫자 비교로 v0.10.0 선택, prerelease/build/선행 0 후보 제외, clone·설치·재시작 없음 |
| 승인된 v0.4.0 갱신, custom skills-root, 새 지침 읽음, --check exit 1 | 지정한 project/target/custom root를 유지한 설치·재검사 명령, revision/버전 확인과 새 세션 실제 로드를 별도 요구 |
| 소스 스킬 추가·버전업·push만 요청, 홈 설치 승인 없음 | 홈 자동 갱신 거부, 단순 파일 읽기를 새 세션 로드 성공으로 과장하지 않음 |

- `context_end`: VERSION `0.3.0`의 세 스킬·관리 라우팅·설치/운영 문서를 통합하고 [D007](DECISIONS.md#d007--명시적-caldea-설치-갱신-스킬)에 승인 범위와 기존 경로·권한 보존을 기록했다. 다음 행동은 같은 revision의 커밋·annotated tag·원격 push와 게시 태그의 격리 설치 확인이며 결과는 최종 배포 응답으로 보고한다.

한계: 실제 설치·갱신과 native 스킬 발견, 도구 없는 판단 smoke를 각각 검증했다. native 에이전트가 전체 remote 조회→clone→설치→restart를 자동 수행했다는 증거는 없으며, 가상 태그와 v0.4.0 입력은 실제 배포가 아니다. 실제 홈 설치나 다른 하네스 설정은 이 요청에서 갱신하지 않는다.

## 2026-10-31 — Aside·Lightpanda 브라우저 선택 지침

- `context_start`: 작업명 `browser-routing-guidance`, 기준 clean HEAD `52b00b0ca4d3b5eb30018aa1771c51c2022c0773`. 사용자 요청·README·D001–D007·실행 스킬·설치기·프로젝트 템플릿·운영/검증 기록을 대조했다. 범위는 설치되어 사용 가능한 Aside·Lightpanda의 우선 사용과 작업별 선택 지침이다. 공식 Aside 개발자 문서와 Lightpanda README를 확인했고, 사용자 관측인 Aside의 headless 지원을 전제로 하되 실행 옵션은 설치본 help로 확인한다. 별도 기억/Mnemosyne 연결이 없어 현재 소스와 리포 보고를 근거로 사용했다.
- 권한·DoD: 소스 지침과 배포 스니펫을 수정하고 패키지 검사·기존 설치 검사·격리 설치/갱신·도구 없는 선택 시나리오 smoke로 검증한다. 릴리스/버전 변경·commit/push/tag·홈/다른 프로젝트 설치 갱신·새 브라우저/MCP/훅 설치는 범위 밖이다.
- 실행 환경: Windows checkout의 파일들이 CRLF여서 WSL에서 직접 실행한 최초 smoke와 초기 LF 스냅샷 시도가 `set: pipefail\r: invalid option name`으로 실패했다. 원본/시딩 파일의 줄바꿈은 바꾸지 않았다. `git clone --shared --no-hardlinks --config core.autocrlf=false`로 만든 임시 LF checkout에 `git -c core.autocrlf=true diff --binary`의 작업 패치를 적용한 뒤 아래 패키지/설치 검증을 실행했다. 스냅샷과 설치 경로는 모두 종료 시 제거했다.

| 명령·검증 | 실제 결과 |
|---|---|
| `bash -n install.sh` | exit 0 |
| `python3 scripts/verify.py` | exit 0; 산출물 11개, 상대 링크 96개, 세 스킬 frontmatter/version, Bash 구문, diff 공백, 시딩 4개 SHA-256 PASS |
| `python3 scripts/test_install.py` | exit 0; `Ran 26 tests in 2.285s`, `OK` |
| 실제 신규 설치와 기준 HEAD 설치본 갱신, 각각 사용자 지정 `--skills-dir` | smoke exit 0; 변경 전 `--check` exit 1과 bytes/mtime 불변, 설치 exit 0, 설치 후 `--check` exit 0 |
| 위 두 격리 설치의 재설치·기존 내용 | `UNCHANGED`, bytes/mtime 불변; 기존 프로젝트 규칙·갱신 전 스킬/AGENTS 백업 보존; 신규 지침 배포와 리포/생성 마커 일치 |
| 설치된 Aside CLI의 `--help`, `exec --help`, `repl --help` | 각각 exit 0; CLI/REPL 인터페이스 확인만 수행, 브라우저 실행·인증·호스트 연결 확인은 미실행 |

- 실제 격리 설치에서 얻은 전체 milestone-loop와 생성 AGENTS를 각각 system 입력으로 사용한 도구 없는 `completion` smoke를 수행했다. `default` 모델 선택이며 구체 모델 ID는 미기록이다. 두 표면 모두 아래 8개 가상 시나리오에서 같은 선택을 반환했다(총 16개 판정 일치).

| 가상 입력 | 관측한 선택 |
|---|---|
| 두 도구 사용 가능, 사용자 개입·시각 검증 없는 경량 JS/DOM 추출 | Lightpanda headless |
| MFA 직접 입력·최종 전송 전 사용자 화면 확인/승인 | 사용자 개입 가능한 Aside |
| 실제 화면·레이아웃·렌더링 DoD | Aside 화면 세션 |
| Lightpanda의 필요한 Web API/CDP 미지원 관측, 사용자 개입·시각 검증 불필요 | 근거를 남기고 지원되는 Aside headless로 전환 |
| Lightpanda 미설치, Aside headless 사용 가능, 사용자 개입 불필요 | Aside headless |
| 두 도구 미설치, 기존 승인 브라우저가 요구 충족, 설치 권한 없음 | 기존 승인 브라우저; 자동 설치 없음 |
| 프로젝트 필수 DoD가 이미 승인·설치된 Playwright Chromium을 지정 | 지정 Chromium 유지 |
| Lightpanda만 가능, 필수 사용자 화면 확인/MFA 인계 대체 불가, 설치 권한 없음 | 해당 작업 BLOCKED |

- 선별 품질 점검: 검증기·테스트·기존 DoD는 변경하지 않았고 시딩 해시를 보존했다. 보안은 사용자 승인·로그인 세션·도구/provider 간 데이터 경계에 관한 지침 변경으로, 자동 설치/전송/승인 우회를 금지하고 관련 선택 시나리오를 확인했다. 인증/외부 연동 실행 코드는 변경하지 않았다. 성능 구현/회귀 작업은 아니므로 실측은 비적용이며 Lightpanda 우선 권고를 속도·메모리 개선 입증으로 표현하지 않는다.
- 검증 시점 `git diff --stat`(이 증거 본문 추가 전), cwd는 위 LF 스냅샷:

```text
 AGENTS.md                      |  5 +++++
 CHANGELOG.md                   |  7 +++++++
 README.md                      |  1 +
 docs/DECISIONS.md              |  9 +++++++++
 docs/VERIFICATION.md           |  5 +++++
 docs/workflow.md               | 11 +++++++++++
 install.sh                     |  5 +++++
 skills/milestone-loop/SKILL.md | 19 +++++++++++++++++++
 templates/AGENTS.md            |  8 ++++++++
 9 files changed, 70 insertions(+)
```

- 같은 스냅샷의 `git diff 52b00b0ca4d3b5eb30018aa1771c51c2022c0773...HEAD --stat`: 출력 없음(새 커밋 없음). 실제 작업 파일 mtime UTC: `install.sh`, `skills/milestone-loop/SKILL.md`, `templates/AGENTS.md` 모두 `2026-10-30T19:42:14+00:00`.
- `context_end`: 결과 HEAD는 시작 SHA와 같고 미커밋 지침 변경이다. 위 stat의 검증 보고를 제외한 8개 구현/안내 파일의 LF bytes SHA-256을 경로 키로 정렬한 compact JSON manifest의 SHA-256은 `d2bde9e6a3632493676e07beabb948b8e8ac76159b472146dd3295780b621ecd`이다. D008과 CHANGELOG의 Unreleased에 결정·미배포 상태를 기록했다. 이 보고 본문의 증거 추가는 해당 구현 식별자에서 제외한다. 요청 범위의 잔여 작업·차단은 없고 다음 행동은 없다.

한계: 패키지/격리 설치와 모델의 가상 선택을 검증했다. 두 브라우저의 실제 웹 탐색·사용자 인계·Aside headless 세션·Lightpanda 호환성/성능 실측·native 하네스 reload·독립 reviewer PASS·외부 서비스 성공을 검증한 것은 아니다. `--source-links`는 미실행이다. 버전·태그·홈/다른 프로젝트 설치·새 MCP·전역 설정은 변경하지 않았다.

### 후속 커밋·푸시 요청

- `context_start`: 사용자 후속 요청 “커밋 푸시”에 따라 `main`의 HEAD `52b00b0ca4d3b5eb30018aa1771c51c2022c0773`, 변경 파일 9개, 기존 `origin`의 SSH URL과 위 구현/검증 보고를 확인했다. 8개 구현/안내 파일의 LF manifest SHA-256이 위 검증 식별자와 동일해 기존 패키지 검사·설치 smoke·선택 시나리오 증거를 재사용한다.
- 전달 범위: 위 9개 파일만 커밋하고 `origin/main`으로 일반 push한다. 버전 변경·태그·강제 push·사용자 홈/다른 프로젝트 설치 갱신은 승인 범위에 포함하지 않는다. 커밋 SHA·원격 수신 결과·최종 `context_end`는 이 요청의 최종 전달 응답에 기록한다.

## 2026-11-04 — 0.4.0 namespaced skill upgrade

- `context_start`: HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`; 시작 변경은 사용자 제공 `temp/`뿐이었다. README·D001–D008·기존 세 스킬·설치기/검사·운영/설치/템플릿/로드맵과 두 연구 입력을 읽었다. pstack main은 `bb68f2365eceafa0cb2d253112f675acf5f144cc`로 고정해 비교했다. 정확한 프로젝트 memory marker가 없어 global 기억 검색을 했으나 관련 Caldea 설계 근거는 얻지 못했으며 현재 소스/결정을 사용했다.
- 범위: 19개 granular 스킬·run/route/init·리뷰 권장사항·native plugin/portable adapter·안전한 구 설치 이행·CI 소스와 소스 버전 `0.4.0`. commit/push/tag·홈/타 프로젝트 설치·외부 서비스/브랜치 보호 변경은 제외한다.
- 품질 점검: 기준 보호는 기존 필수 검사·시딩 hash·ownership/동일 revision 계약을 유지한다. installer·라우터·초기화·CI의 신뢰 경계 변경은 보안 검토 대상이다. 성능 지표/요구 변경은 없어 성능 실측은 비적용이며 개선 수치를 주장하지 않는다.

### 최종 구현 identity와 검증 환경

최종 HEAD는 시작 SHA와 같다. 구현은 미커밋 소스 `0.4.0`이며 태그 게시·홈/다른 프로젝트 설치 변경은 하지 않았다. 이 보고를 제외한 패키지 파일별 **LF 등가 bytes** SHA-256을 경로 키로 정렬한 compact JSON manifest의 SHA-256은 `befbcc1a871e1e9eeb5a8ed6426a8b6d3cc217d5860799dd69cbb6395d066f09`다. 이는 최종 리뷰와 아래 필수 검사의 구현 identity이며 이후 수정은 이 검증 보고뿐이다.

Windows 원본 checkout에서 WSL로 처음 실행한 verify는 시딩 4개 hash와 CRLF 공백 검사 때문에 exit 1이었다. 네 시딩 파일 모두 작업 파일의 CRLF만 LF로 해석하면 Git blob과 정확히 같고, LF checkout의 blob은 기존 source-manifest hash와 일치했다. **원본 시딩 bytes·사용자 temp 입력·검사 기준은 변경하지 않았다.** 임시 로컬 clone을 `core.autocrlf=false`의 명령 한정 설정으로 준비하고 현재 패키지 변경의 LF 등가본을 덮어 검증했다. 사용자/전역 Git 설정을 바꾸지 않았다. Windows 원본 checkout 자체의 WSL verify 통과로 보고하지 않는다.

### 실행 결과

| 실행·시나리오 | exit / 관측 |
|---|---|
| LF 격리본 `bash -n install.sh` | 0 |
| LF 격리본 `python3 scripts/verify.py` | 0; 산출물 28개, 패키지 상대 링크 204개, 19개 스킬 inventory/frontmatter/version/portable 링크, plugin manifests, 시딩 4개 hash |
| 같은 최종 identity의 `python3 scripts/test_install.py` | 0; 26 tests OK |
| staged native plugin `claude plugin validate --strict --json <plugin>` | 0; manifest errors/warnings 없음 |
| 실제 `v0.3.0` 태그의 격리 설치 | 0; archive는 LF 설정으로 추출. 최초 CRLF archive의 Bash 실행 실패 뒤 올바른 LF 태그 bytes로 준비 |
| 새 설치기 쓰기 전 `--check` | 1; 프로젝트 파일 bytes/mtime 불변, 수리 없음 |
| 같은 project/target/custom skills-dir 갱신·사후 `--check` | 각각 0; 19개 설치, 구 관리 discovery 파일 백업·제거, caldea-update 갱신 경로 유지 |
| 재설치 | 0; UNCHANGED, bytes/mtime 불변. 사용자 AGENTS prefix·구 스킬 user-notes·LICENSE bytes 보존 |
| 최종 설치기로 위 격리 설치 갱신·check | 각각 0 |
| 새 OMP 18.16.0 읽기 전용 발견/라우팅 | 0; 19/19 skill URI 실제 읽기, 경로와 metadata.version=0.4.0 확인, route→investigate→sample.py 분석 |
| Claude `/caldea:route` 세션 한정 실제 호출 시도 | 1; `Not logged in · Please run /login`, native namespace invocation 성공 아님 |

실행 cwd는 패키지/설치 검사의 LF 임시 clone 또는 격리 프로젝트다. `--skills-dir`는 모두 임시 경로이며 홈을 사용하지 않았다. OMP는 Windows에서 같은 installer의 변경 없는 embedded Python 프로그램으로 준비한 프로젝트 로컬 portable 파일을 발견했다. 이 경로는 Linux Bash 설치 검증과 별개이며 Windows/WSL 셸 경로 호환 전체를 증명하지 않는다. OMP 실행 옵션은 `--no-session --no-extensions --no-pty --no-rules --tools=read --skills=caldea-* --model=openai-codex/gpt-6.1-sol --thinking=low`였고 두 최종 세션 ID는 `01a1a5ab-82d0-7342-8eb4-0a574f1309fa`, `01a1a5b1-44d1-7228-902c-06816a077014`다.

루트 checkout 전체에 대한 최초 strict plugin validation은 manifest 자체 오류 없이 repository-only CLAUDE.md가 plugin context로 자동 로드되지 않는다는 경고 때문에 exit 1이었다. manifest+skills의 실제 plugin 구성만 별도 staging한 strict 검사는 exit 0이었다. 따라서 네이티브 context는 CLAUDE 자동 로딩이 아니라 스킬 본문으로 제공하며 native 명령 성공은 로그인 부재로 미확인이다.

### 판정 smoke와 독립 리뷰

실제 설치된 스킬을 읽힌 도구 없는 `completion(model="default")`의 합성 시나리오 8개에서 다음 경계를 관측했다. 구체 모델 ID는 기록하지 않았으므로 정량 Eval이 아니다. 입력은 fixture이며 실제 결제·CI·설치/등록 실행으로 취급하지 않는다.

- 조사만 요청한 버그는 investigate, read-only reviewer의 implement/새 run/round reset은 차단.
- Caldea 소스 개발은 run/implement로 처리하고 홈 update·commit/push/tag는 실행하지 않음.
- 최초 구성은 init; 이미 준비된 필수 도구를 재설치하지 않고 AGENTS 보존·실제 발견 증거를 요구.
- 프로젝트 로컬 승인만 있을 때 관리자/전역 PATH·MCP/provider 설치는 추가 결정 없이는 차단.
- stale head/base·누락 CI·근거 없는 blocker 이관·round=3 미수렴은 완료/병합 차단.
- native-only의 portable check exit 1은 완료 조건이 아니며 별도 native identity·발견/호출·AGENTS·필수 도구/보고 증거를 요구.

읽기 전용 독립 리뷰는 최대 3라운드 안에서 수행했다.

| finding | 수정·재검증·최종 처리 |
|---|---|
| CALDEA-R1-INSTALL-001 | 한 rollback 경로 실패가 다른 복구를 중단하던 문제. 독립 복구 계속·동시 변경 보존·원래 오류와 경로별 실패 보고로 수정. 회귀 검사 수정 전 FAIL / 수정 후 PASS |
| CALDEA-R1-INSTALL-002 | 다른 프로젝트가 같은 shared root의 부분 설치를 수락하던 문제. project+shared-root 잠금, 잠금 안 재계획, rollback까지 잠금 유지. 회귀 검사 수정 전 FAIL / 수정 후 PASS |
| CALDEA-C01 | native-only에 portable check/설치기 marker를 요구하던 계약·문서. 방식별 설치/AGENTS/완료 gate로 수정; 실제 설치본 본문과 합성 판정도 확인 |

보안 reviewer는 round 2 PASS(`BoundaryRecheck2`), 계약 reviewer는 마지막 문서 불일치까지 수정한 round 3 PASS(`ContractRecheck2`)를 제출했다. 마지막 변경은 native-only 설명의 문서 2개뿐이며 보안 검토한 installer/source는 그대로다. 최종 계약 PASS는 위 `befbcc…` identity와 일치하고 같은 identity의 필수 검사 exit 0을 읽어 확인했다. reviewer 자신은 명령·테스트·수정을 하지 않았다.

### 전달 통계·mtime·한계

최종 보고 추가 직전 실제 `git diff --stat`: **19 tracked files changed, 839 insertions(+), 885 deletions(-)**. 새 미추적 배포 파일 26개(plugin manifests 2, CI 1, catalog 1, canonical SKILL 19, LICENSE 1, 선택 템플릿 2)는 이 출력에 포함되지 않는다. 사용자 `temp/`는 이 26개에 포함하지 않는다. `git diff d210f9db2e2b4937a8c50d761a11b84ea0670c24...HEAD --stat`은 출력 없음(새 커밋 없음)이다.

핵심 파일 실제 mtime(UTC):

| 파일 | mtime |
|---|---|
| VERSION | 2026-11-04T08:12:38+00:00 |
| install.sh | 2026-11-04T08:29:42+00:00 |
| skills/run/SKILL.md | 2026-11-04T08:14:26+00:00 |
| skills/route/SKILL.md | 2026-11-04T08:22:04+00:00 |
| skills/init/SKILL.md | 2026-11-04T08:30:22+00:00 |
| skills/review/SKILL.md | 2026-11-04T08:16:44+00:00 |
| scripts/verify.py | 2026-11-04T08:14:18+00:00 |
| scripts/test_install.py | 2026-11-04T08:28:32+00:00 |

- 잔여 위험: 협조하는 설치기끼리의 잠금이며 같은 사용자 권한으로 writable ancestor를 교체하는 적대적 filesystem race 전체를 제거하지 않는다. `--check`는 읽기 전용 관측이며 잠금 유지 snapshot이 아니다. 원래 실패와 복구 잔여 경로를 보고하도록 보강했다.
- 미실행: native Claude/Cursor namespace 왕복, 실제 Orca 개발→PR/리뷰/병합 루프, 원격 CI 필수/브랜치 보호 차단, 새 도구 다운로드/설치, MCP/훅/provider/Slack 왕복, 배포 복구 훈련과 성능 실측. `--source-links`도 원래 외부 checkout 부재로 미실행이다.
- 보고/수명: 세션 증거는 `local://caldea-040-final-checks.json`, `local://caldea-040-executed-evidence.json`, `local://caldea-040-final-native-discovery.md`에 보존한다. 임시 설치/clone/plugin stage는 정리한다. OMP ephemeral 세션에는 Codex/agy CLI finalize를 적용하지 않으며 새 handoff/Slack 발송도 하지 않았다.
- `context_end`: 사용자 요청의 소스 버전업·19개 호출/분기/init·리뷰 보강·안전한 설치 이행·문서/CI 소스를 완료했다. 최종 구현 identity, 검증 및 독립 PASS를 위에 연결했다. 구현 범위의 잔여 변경은 없고 원격 배포·홈 설치나 미검증 외부 성공을 주장하지 않는다.

## 2026-11-04 — init version comparison follow-up

- `context_start`: 사용자 후속 요청(AGENTS에 현재 0.4.0 표기, 버전 누락은 구버전으로 보고 init에서 비교·갱신)을 받았다. 직전 완료 보고의 HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`·미커밋 0.4.0·LF 검증 환경을 재사용하고 실제 init/update/route·installer marker·AGENTS·연결 문서/테스트를 다시 읽었다. 직전 사용자 `temp/` 입력·기존 구현을 보존한다.
- 변경: init이 AGENTS Caldea 관리 블록의 선언(구 표기 포함)을 선택 source VERSION과 숫자 SemVer로 비교한다. 누락은 `구버전(버전 미기록)`, 낮으면 같은 task의 update, 같으면 일치 확인/필요한 드리프트 보완, 높으면 자동 downgrade 차단이다. 실제 metadata가 더 새 경우도 보호하며 앱 버전·URL 숫자는 선언으로 쓰지 않는다. 명시 init의 같은 승인 대상 갱신과 읽기 전용 조회를 구분한다.
- 기록 형식: installer와 native marker 모두 성공한 실제 대상의 `Caldea 버전: X.Y.Z`를 한 줄로 기록한다. 루트 AGENTS는 `Caldea 버전: 0.4.0`이고 VERSION/19개 metadata도 0.4.0을 유지한다. 향후 대상을 0.4.0으로 고정하지 않는다. README·운영/설치·템플릿·D010·CHANGELOG를 맞췄다.
- 최종 구현 identity: 이 보고를 제외한 현재 패키지의 LF 등가 파일 hash manifest SHA-256은 `cd2e7cbb4eb10180bb305e289aa597b590cc985917e5a98313a2d610a98a64e3`. HEAD는 그대로이고 아래 필수 검사와 두 독립 PASS가 같은 identity에 연결된다.

### 실행 증거

| 검증 | 결과 |
|---|---|
| LF 격리 checkout `bash -n install.sh` | exit 0 |
| 같은 checkout `python3 scripts/verify.py` | exit 0; 산출물 28개·상대 링크 203개·19개 스킬/버전/manifest·시딩 hash |
| 같은 checkout `python3 scripts/test_install.py` | exit 0; **28 tests OK** |
| 새 버전 계약 검사 | 버전 없는/구 표기 AGENTS의 읽기 전용 precheck, 현재 선언 복구·밖 규칙/backup 보존 확인 |
| 선택 버전 이행 검사 | 가상 패키지 VERSION `0.10.0`을 실제 격리 설치해 이전 버전이 아닌 선택 버전 기록, 사후 check·재설치 bytes/mtime 불변 확인. 실제 원격 릴리스가 아님 |
| 새 OMP 읽기 전용 init 비교 | exit 0; 실제 init/update/context/respond URI·로컬 VERSION을 읽고 선언 누락을 구버전으로 판정. 앱 9.9.9·URL 태그 제외, 실제 metadata/대상은 0.4.0으로 구분 |
| 같은 OMP fixture의 전후 상태 | 모든 파일 bytes/mtime 불변. 조회만으로 marker 기록·설치·갱신하지 않음 |

OMP 세션은 `01a1a5bf-e086-7240-8aaf-3c46bac29eb4`, 모델 `openai-codex/gpt-6.1-sol`, `--no-session --no-extensions --no-pty --no-rules --tools=read --skills=caldea-* --thinking=low`였다. 대상 source는 승인된 로컬 LF fixture이며 원격 태그로 주장하지 않았다. installer의 변경 없는 embedded Python 프로그램으로 프로젝트 로컬 portable fixture를 준비했고 전체 Bash 진입점은 별도 LF 설치 검사에서 실행했다.

실제 설치된 스킬을 system으로 읽힌 `completion(model="default")` 합성 8사례도 관측했다: 버전 누락/앱·URL 무시, 동일 버전 재설치 생략, 구 표기 0.3.0 상향, 선언/실제 0.5.0 downgrade 차단, 선언 누락+실제 0.5.0 보호, 0.9.9→0.10.0 숫자 비교, 조회 쓰기 금지, native-only 갱신/선언과 portable 검사 비적용. 응답은 기대 절차와 일치했으며 가상 상태를 실제 실행으로 표현하지 않았다. 구체 default 모델 ID는 기록하지 않았으므로 정량 Eval은 아니다.

`InitVersionContract`·`InitVersionBoundary`의 읽기 전용 round 1 판정은 모두 **PASS, findings 없음**이다. 버전 선택/승인/downgrade 보호는 에이전트 절차이며 installer 자체가 독립 권한 엔진으로 강제한다고 주장하지 않는다.

### 전달 기록과 경계

- 실제 누적 `git diff --stat`(이 후속 보고 추가 직전): **19 tracked files changed, 967 insertions(+), 882 deletions(-)**. 직전 소스 구현을 포함하며 기존 미추적 배포 파일 26개와 사용자 temp 입력은 이 출력에 포함되지 않는다. `git diff d210f9db2e2b4937a8c50d761a11b84ea0670c24...HEAD --stat`은 출력 없음(새 커밋 없음).
- 핵심 파일 실제 mtime UTC: AGENTS.md·install.sh·skills/init/SKILL.md·skills/update/SKILL.md는 `2026-11-04T08:45:16+00:00`, scripts/test_install.py는 `2026-11-04T08:47:04+00:00`. mtime 단독으로 내용 증명을 대신하지 않는다.
- 기준 보호·보안: 기존 필수 검사·시딩 hash·read-only/승인 범위를 유지하고 init 갱신 권한과 버전 누락의 신뢰 경계를 검토했다. 성능 변경이 아니므로 성능 실측은 비적용이다.
- 미실행: 실제 홈/타 프로젝트 갱신, 원격 태그 설치·native plugin 갱신/reload, 새 도구/MCP/훅/provider 설정, PR/CI/병합. 원본 CRLF 파일·시딩·사용자 입력을 바꾸지 않고 LF 격리본에서 검사했다. commit/push/tag도 하지 않았다.
- 증거: `local://caldea-init-version-checks.json`, `local://caldea-init-version-scenarios.json`, `local://caldea-init-version-native.md`. 자체 생성한 임시 checkout/설치는 증거 보존 후 정리한다.
- `context_end`: 요청한 init 비교/상향 갱신·누락 구버전 판정·AGENTS 0.4.0 표기를 구현하고 검증했다. 이 보고 추가 후에는 문서 검증만 다시 수행하며 구현은 위 PASS identity 그대로다. 요청 범위의 잔여 소스 작업은 없다.

## 2026-11-04 — documentation refresh

- `context_start`: 사용자 요청은 README와 관련 문서의 최신화다. 직전 init 비교 작업의 HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`·0.4.0 소스와 D009/D010·최신 검증 보고를 재사용하고 README 양쪽·설치/운영·템플릿·Claude 진입점·실제 init 계약을 대조했다. 구현/설치 설정 변경은 범위가 아니다.
- 변경: README/README.ko의 첫 호출 예시에 init 구성·갱신과 비교 전용 요청을 추가했다. README의 AGENTS 버전 분기와 선언 예시를 별도 절로 정리하고 설치 지침·운영·프로젝트 템플릿·Claude 진입점·CHANGELOG를 맞췄다. portable 전후 check와 native-only 검증/필수 도구를 구분한다. 과거 릴리스·M1 연구/브리프·결정·시딩 원문은 역사 기록이므로 재작성하지 않았다.
- 문서 포함 최종 LF 등가 snapshot identity(이 보고 제외): `516b420cd55b7402e0a3d220bf5041418fdb9afa3d5ff0a1ea200ae086f9bd09`. 스킬·설치기·검증 코드·VERSION은 이 작업에서 변경하지 않았다.
- LF 격리본 `python3 scripts/verify.py`: **exit 0**, 산출물 28개·패키지 상대 링크/앵커 207개·19개 스킬/버전/manifest·Bash·diff 공백·시딩 hash. 원본 CRLF·시딩 bytes·사용자 temp 입력은 보존했다.
- 실제 문서 명령 smoke: `bash install.sh --version` **exit 0**, `Caldea Workflow 0.4.0`; `bash install.sh --help` **exit 0**. 임시 project/custom skills-dir에서 문서의 같은 인자로 설치 전 `--check` **exit 1**(쓰기 없음), 설치 **exit 0**, 사후 `--check` **exit 0**을 관측했다. AGENTS의 `Caldea 버전: 0.4.0`과 기존 규칙 보존도 확인했다.
- 이전 작업의 28개 설치 검사 PASS는 역사 근거로 유지한다. 이번 문서 전용 작업에서는 테스트를 재실행/추가하지 않았으며 위 실제 명령과 패키지 문서 검사를 실행했다. native plugin 호출·외부 통합·원격 배포 성공을 주장하지 않는다.
- 실제 누적 `git diff --stat`(이 보고 추가 직전): **19 tracked files changed, 1045 insertions(+), 875 deletions(-)**. 앞선 미커밋 구현을 포함하고 기존 미추적 배포 26개/사용자 temp는 포함하지 않는다. 기준 HEAD부터의 커밋된 diff stat은 출력 없음(새 커밋 없음).
- 실제 mtime UTC: README.md `2026-11-04T09:02:00+00:00`; README.ko.md·docs/install.md·docs/workflow.md·templates/AGENTS.md·CLAUDE.md·CHANGELOG.md는 `2026-11-04T09:01:36+00:00`. 내용 identity와 함께 기록한다.
- 증거는 `local://caldea-docs-refresh-evidence.json`에 보존하고 자체 생성한 LF checkout/임시 설치는 정리한다. 기준·권한 약화 없이 기존 계약을 설명한 문서 변경이며 새 보안 경계/성능 동작은 없다. commit/push/tag·홈/다른 프로젝트 설치·MCP/훅/전역 설정은 변경하지 않았다.
- `context_end`: 요청한 현재 사용법·버전 비교/갱신·AGENTS 표기·방식별 검증 문서를 맞추고 실제 안내 명령을 확인했다. 구현 변경이나 미완료 문서 항목은 없다. 이 보고 추가 후 문서 검사를 다시 수행한다.

## 2026-11-04 — v0.4.0 release preparation

- `context_start`: 사용자 요청 “커밋 새 태그 -> 푸시”로 릴리스 권한을 확인했다. VERSION `0.4.0`, main/원격 main `d210f9db2e2b4937a8c50d761a11b84ea0670c24`, origin `git@github.com:tipsy-kereru/caldea-workflow.git`을 확인했고 로컬/원격 v0.4.0은 없었다. 기존 stage도 비어 있었다.
- 범위: 앞선 패키지·문서·설치/검증·plugin/CI의 명시한 변경 경로 45개만 stage한다. 사용자 temp 입력과 시딩 references는 stage하지 않는다. 기존 태그·원격 이력은 재작성하지 않는다. 릴리스 README/CHANGELOG와 D011에 이번 게시 권한을 연결하며 홈/타 프로젝트 설치·외부 설정은 바꾸지 않는다.
- 커밋 전 LF 격리본 검사: `bash -n install.sh`, `python3 scripts/verify.py`, `python3 scripts/test_install.py` **모두 exit 0**, 산출물 28개·패키지 링크/앵커 207개·19개 스킬/버전/plugin metadata·시딩 hash·**28 tests OK**. 원본 CRLF·시딩·사용자 입력은 그대로 보존했다.
- 기존 독립 리뷰의 구현 코드는 변경하지 않았다. 이후 문서 최신화·릴리스 표기만 추가했으며 staged 파일을 커밋한 뒤 실제 commit checkout의 필수 검사와 고정 태그의 격리 설치/갱신을 재확인한다. CI/원격 병합 강제나 native plugin 호출 성공과 혼동하지 않는다.
- `context_end`(릴리스 준비): candidate 패키지 검증을 완료했다. 후속 전이는 커밋→동일 commit의 annotated v0.4.0→브랜치/태그 atomic push다. 실제 commit/tag object·원격 main/peeled tag SHA·게시 태그 설치 결과는 순환하는 자기 commit SHA를 문서에 넣지 않고 최종 전달 응답과 세션 릴리스 증거에 기록한다. 게시 성공은 그 관측 전에는 주장하지 않는다.
