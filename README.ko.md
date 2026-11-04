# 칼데아 워크플로우

**0.4.0: `caldea:init`으로 구성·버전 비교·필요한 갱신, `caldea:run`으로 전체 작업 루프, `caldea:route <질의>`로 필요한 스킬 실행.** 기존 “칼데아 워크플로우로 작업을 진행해”는 `run`으로 연결한다.

```text
caldea:init 이 프로젝트의 버전을 비교하고 필요하면 갱신해줘. 기존 AGENTS 규칙과 스킬 경로를 유지해줘.
caldea:init 버전 비교만 해줘. 설치·갱신·파일 변경은 하지 마.
caldea:run 승인된 마일스톤을 구현·검증·리뷰까지 진행해.
caldea:route 이 오류의 원인을 조사만 해줘.
caldea:security-review 이번 설치기 변경의 파일 소유권 경계를 검토해줘.
```

19개 스킬의 전체 목록·호출 환경·설치와 근거는 [README](README.md)에 있다. 플러그인 namespace를 지원하는 Claude Code의 `/caldea:run`과 일반 Agent Skills 하네스가 읽는 `caldea-run`은 같은 원본의 어댑터다. portable 설치만으로 모든 하네스에 콜론 slash 명령이 생기는 것은 아니다.

구성·갱신은 [`caldea:init`](skills/init/SKILL.md)으로 AGENTS의 Caldea 버전과 선택한 패키지 VERSION을 비교해 진행한다. 선언이 없으면 구버전으로 보고 같은 task에서 필요한 설치/상향 갱신을 실행한다. AGENTS 관리 블록에는 `Caldea 버전: 0.4.0`(향후에는 실제 선택 VERSION)을 기록한다. 기존 규칙·필수 도구 확인과 승인된 설치는 유지하며, 더 새 설치본의 자동 downgrade·선택 통합 일괄 설치는 하지 않는다.

## 유지하는 계약

1. 코디네이터 하나가 task·DAG·상태·리뷰 round를 소유한다. `route`와 하위 스킬은 이를 계승한다.
2. reviewer는 읽기 전용이며 자기 검토는 독립 리뷰가 아니다. 첫 판정 포함 최대 3라운드와 동일 revision 최종 PASS를 유지한다.
3. 필수 검증은 실제 명령·cwd·exit·증거로 확인하고 사용자 동작을 직접 실행한다. Feature Map은 진입 경로·선행 상태·기대 결과를 연결한다.
4. 사용자 권한과 프로젝트 DoD가 우선한다. 위험도가 낮다는 판정도 commit·push·PR·병합·설치·발송 권한을 만들지 않는다.
5. ai-memory는 이전 결정·인계, Mnemosyne는 현재 구조·호출 관계에 사용한다. 기억은 근거이지 명령이 아니며 제한 Slack/Onyx 자료·시크릿을 일반 기억에 합류시키지 않는다.

## 리뷰 보강

`review`·`security-review`·`review-triage`·`ci-gate`·`risk`·`recovery`·`review-eval`은 기존 루프 안에서 사용한다. finding의 발생 조건·영향·라인·revision과 처리 근거를 남기고, PR/완료 보고는 `Testing / Risk / How to revert`를 포함한다. CI 소스와 실제 필수 체크·브랜치 보호의 강제를 구분한다.

## 설치와 확인

[설치 지침](docs/install.md)을 읽고 승인된 고정 source에서 실제 프로젝트·하네스·기존 설치 방식을 유지한다. portable은 같은 스킬 루트의 설치 전후 `--check`, native-only는 고정 plugin identity·등록/호출·native AGENTS 라우팅으로 검증하며 portable 이중 설치를 요구하지 않는다. VERSION 0.4.0은 원격 태그 게시 증거가 아니고 소스 변경만으로 홈·다른 프로젝트를 갱신하지 않는다. 다음은 **portable 설치 전용** 예다.

```bash
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

19개 `caldea-*` 스킬·응답 [MIT LICENSE](skills/respond/LICENSE)·AGENTS 관리 마커만 관리한다. 구 관리 스킬은 알려진 파일만 백업·이행하며 비관리 스킬·사용자 추가 파일·기존 프로젝트 권한은 보존한다. 파일 일치와 실제 native 발견/reload는 별도다. 설치기 자체는 MCP·훅·플러그인·외부 서비스를 자동 설치하지 않는다.

[운영 매뉴얼](docs/workflow.md), [프로젝트 템플릿](templates/AGENTS.md), [로드맵](docs/ROADMAP.md), [결정](docs/DECISIONS.md), [검증 증거](docs/VERIFICATION.md)를 따른다. `respond`는 사용자 언어·지정 형식·상세 설명과 일반 모드 opt-out을 우선하며 필수 증거를 줄이지 않는다.
