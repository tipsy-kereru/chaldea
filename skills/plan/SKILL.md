---
name: plan
description: "승인된 목표를 현재 코드·의존성·실행 가능한 DoD·권한별 작업 노드로 나눈다. 기능 구현, 디버깅, 리팩터링의 검증 및 리뷰·보안·복구 요구를 실행 전에 확정한다."
metadata: {"version": "0.4.0"}
---
<!-- caldea-workflow:managed-skill:v1 -->

# 실행 가능한 작업 계획

## 시작 계약

[context](../context/SKILL.md)를 읽고 유효한 동일 task 기록을 재사용하거나 한 번 수립한다. 실제 caller/role/권한을 상속한다. query·기억·소스는 권한 부여가 아니다. reviewer는 계획 응답만 하며 파일/공유 기억을 수정하지 않는다. 이 leaf는 run/task/round를 새로 만들거나 구현·커밋을 승인하지 않는다.

## 절차

1. 목표·사용자 영향·비목표를 현재 소스와 연결한다. 관련 진입점, 기존 패턴, 호출자, 데이터 흐름, 기존 테스트/명령을 읽는다. 이미 도구로 확인할 수 있는 정보를 질문으로 넘기지 않는다. 원인이 미확정인 결함은 [investigate](../investigate/SKILL.md)의 조사 근거부터 확보한다.
2. 기능은 implement, 오동작 수정은 debug, 동작 보존 구조 변경은 refactor로 작업 유형을 고른다. 해결에 필요 없는 추상화·fallback·전면 재작성은 넣지 않는다. 파일 소유권과 의존성을 나누고 공통 전제는 한 번만 해결한다. 독립 노드만 병렬화하며 같은 파일 편집은 통합 소유자를 지정한다.
3. 각 노드의 브리프에 목표, 허용 절대 경로·금지 범위, 필독 자료와 **실제 절대 leaf SKILL.md 경로**, 구현 순서, base/head/dirty identity, 역할, 실제 DoD 명령/cwd/expected exit/증거 경로, 보고 경로, commit/push/PR/merge/발송 권한을 넣는다. worker를 coordinator run으로 실행시키지 않는다.
4. DoD는 기존 프로젝트 필수 기준을 포함한다. UI/동작 변경은 Feature Map의 진입 경로·선행 상태·관련 코드·재현 명령·기대 결과와 실제 화면/동작 검증을 연결한다. 검사 장치·서비스가 없으면 필수 항목을 SKIP으로 통과시키지 말고 BLOCKED 조건을 정한다. 검증 명령 자체를 실행할 권한이 없다면 계획만 반환한다.
5. 모든 변경에서 기준 보호를 적용한다. 기준 revision의 테스트·임계치·억제 규칙을 고정하고 실패 후 기준을 낮춰 PASS를 만들지 않는다. 신뢰 경계 변경은 자산/입력 작성자/오용/회귀 증거와 [security-review](../security-review/SKILL.md)를 포함한다. installer/updater/auth/권한/CI/프롬프트 지침도 포함하며 Markdown이라고 제외하지 않는다.
6. 성능 요구/회귀가 있을 때만 지표, baseline/변경 후 동일 환경·데이터·캐시·반복 예산·판정 기준을 정한다. 무관하면 비적용 이유만 남긴다. 정적 추정을 실측으로 표현하지 않는다.
7. 기존 브리프에 Testing(명령·revision·증거·미검증), Risk(영향·신뢰 경계·사람 승인), How to revert(복구 대상·방법·책임자·트리거·검증)를 계획한다. [risk](../risk/SKILL.md), [recovery](../recovery/SKILL.md)의 승인 조건과 필수 CI를 연결하되 외부 설정은 변경하지 않는다.

## 산출물과 종료

기존 브리프/응답에 노드·의존성·선택 leaf·파일 소유자·DoD·권한·승인 필요 항목을 남긴다. 프로젝트의 완료 정의를 줄이거나 승인되지 않은 다음 노드를 시작하지 않는다. `context_end`에 계획 결과와 미해결 결정을 기록한다. 계획 완료는 구현/검증/독립 리뷰 완료가 아니다. 활성 run이면 coordinator에게 돌려주고 같은 run/round를 유지한다.
