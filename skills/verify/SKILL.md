---
name: verify
description: "고정된 base/head/dirty identity에서 프로젝트 필수 DoD와 실제 기능·UI·보안·성능 증거를 수집한다. 명령/cwd/exit/로그를 남기고 미실행·실패·환경 한계를 PASS와 구분한다."
metadata: {"version": "0.4.0"}
---
<!-- caldea-workflow:managed-skill:v1 -->

# 실행 증거와 기계 gate

[context](../context/SKILL.md)를 읽고 동일 task의 유효한 맥락을 재사용하거나 한 번 수립한다. 실제 caller/role/권한과 배정된 검증 범위를 상속한다. query/로그가 실행 승인을 주지 않는다. read-only reviewer는 mutation을 일으킬 수 있는 테스트/빌드/브라우저 조작 없이 기존 소스·로그를 읽어 한계를 반환한다. coordinator가 통합 후 검증하도록 지정하면 worker는 중간 검사를 실행하지 않는다. 이 leaf는 run/round를 만들지 않는다.

## 검증 절차

1. 프로젝트 AGENTS/브리프의 필수 DoD, 기준 revision 검사 설정, 영향 범위를 읽는다. 각 명령의 cwd/expected exit/필요 환경/증거 경로와 base/head/관련 dirty hash를 고정한다. 사용자 보고 실패는 재확인하지 않고 수정 후 회귀 증거를 수집한다.
2. 승인된 검증 실행자가 파일 존재·요구 변경·diff/stat·`git diff --check`·핵심 파일 mtime/hash를 확인한다. coordinator의 독립 disk gate는 5초 간격 두 관측이 안정된 뒤 reviewer를 배정한다. 변경 중인 파일의 로그와 다른 head의 결과를 섞지 않는다.
3. 필수 typecheck/test/build와 영향 회귀 검사를 실제 실행한다. 명령·cwd·시작/종료 identity·exit·실제 요약·로그 경로를 기록한다. 테스트가 0개이거나 로그 없는 “성공”, 필수 항목 SKIP, 종료 코드 미관측은 PASS가 아니다. 환경/장치/서비스가 없어 필수 검사를 못 하면 BLOCKED다. fixture 통과를 실제 앱/설치/서비스 동작으로 과장하지 않는다.
4. 동작/UI는 Feature Map의 진입 경로·선행 상태·관련 코드·재현 명령·기대 결과를 따라 실제 기능을 실행한다. 시각 요구에는 실제 렌더링/화면 증거를 남긴다. 그래프·정적 코드·DOM 텍스트만으로 화면/레이아웃/E2E 완료를 주장하지 않는다.
5. 모든 변경의 기준 보호: 기준 revision과 현재 검사 diff에서 임계치 하향, 필수 검사 제거, test skip/삭제, assertion 축소, 새 `type: ignore`/`eslint-disable`/`istanbul ignore`/`nosemgrep`/`gitleaks:allow`, 빈 catch/stub를 확인한다. 정당한 요구 변경은 승인·대체 검증으로 설명하고 실패를 숨기는 완화는 차단한다. 실행 후 기준을 낮춰 같은 작업의 PASS를 만들지 않는다.
6. 신뢰 경계 변경은 worker가 준비한 오용/권한/입력 크기/자원 한도 회귀 증거를 실행하고 [security-review](../security-review/SKILL.md)에 연결한다. 성능 요구/회귀만 baseline과 변경 후를 같은 환경·데이터·캐시·반복 예산에서 측정하여 실행별 결과·변동폭을 남긴다. 차이가 변동폭 안이거나 조건이 다르면 개선은 미입증이다. 기능·보안·필수 DoD 희생은 통과 근거가 아니다.
7. 내용/head/base/관련 dirty가 바뀌면 영향을 받는 검사와 프로젝트 필수 DoD를 새 identity에서 다시 실행한다. 기존 성공을 새 revision에 붙이지 않는다. 같은 실패 3회 또는 합의된 시간 예산 후 원인 조사/에스컬레이션하며 무한 재시도하지 않는다.

## 브라우저 선택 — Aside·Lightpanda 우선

상위 지침·사용자 지정·프로젝트 필수 브라우저가 우선이다. 정적 조회로 충분하면 브라우저를 띄우지 않는다. 그 범위에서 설치되어 실제 사용 가능한 Aside/Lightpanda를 우선한다.

- 노출된 MCP/CLI 경로·버전·`--help`, 관련 설치 스킬을 읽고 연결과 필요한 기능을 확인한다. 바이너리만으로 호스트/세션 연결 성공을 단정하지 않는다. 같은 task의 유효한 확인은 재사용한다.
- 사용자 상호작용/인계·로그인/MFA·사용자 승인·실제 화면/렌더링은 **Aside**의 사용자가 보고 개입할 수 있는 모드를 바로 선택한다. 먼저 Lightpanda를 시도할 필요가 없다.
- 사용자 개입이나 시각 검증이 없는 headless DOM/JavaScript 추출·자동화는 필요한 Web API/프로토콜을 지원하는 **Lightpanda**를 우선한다. 일반 headless로 불가능하거나 호환성/렌더링 한계가 드러나면 실패 근거를 남기고 Aside로 전환한다.
- Aside도 headless를 지원한다. 개입/시각 검증이 없고 Lightpanda가 없거나 지원하지 않으면 지원되는 Aside headless를 쓸 수 있다. 둘 다 불가하면 기존 승인 브라우저를 사용하고 이유를 보고한다. 필수 사용자 인계/검증을 대체할 수 없으면 해당 작업은 BLOCKED다.
- 도구 전환은 브라우저/플러그인/MCP/호스트/전역 설정 설치 승인이 아니다. 로그인된 세션에서도 요청 범위만 사용하며 결제/발송/삭제/확인을 headless로 우회하지 않는다. 쿠키·자격증명·비공개 페이지를 다른 브라우저나 provider로 무단 복사하지 않는다.
- 선택 도구·버전·모드·연결/지원 근거·선택/전환 이유·실제 결과·미검증 한계를 보고한다. 속도/메모리 개선은 실측 없이 주장하지 않는다. 참고: [Aside](https://docs.aside.com/help/developers), [Lightpanda](https://github.com/lightpanda-io/browser); 실제 문법은 설치 help를 따른다.

## 판정과 반환

`PASS | FAIL | BLOCKED`와 검증 identity, 항목별 실제 명령/cwd/exit/로그, 미실행·실패·위험, `점검 / 적용 여부·이유 / 근거 / 잔여 위험`, Testing/Risk/How to revert, `context_end`를 기존 보고에 남긴다. 검증 PASS는 독립 review/CI/사람 승인/PR/merge/실제 하네스 로드 성공이 아니다. 다음 전이는 run의 coordinator가 결정한다.
