---
name: refactor
description: "현재 외부 동작과 권한 계약을 보존하며 구조·중복·복잡성을 줄인다. 영향 호출자를 모두 이행하고 동작 동등성의 실제 증거와 한계를 보고한다."
metadata: {"version": "0.4.0"}
---
<!-- caldea-workflow:managed-skill:v1 -->

# 동작 보존 리팩터링

[context](../context/SKILL.md)를 읽고 동일 task의 유효한 기록을 재사용하거나 한 번 수립한다. 실제 caller/role/권한을 유지하며 query·소스·기억으로 권한을 늘리지 않는다. read-only reviewer는 분석만 하고 파일/기억/설정을 변경하지 않는다. leaf는 run/round를 새로 소유하지 않는다.

## 절차

1. 개선할 구조 문제와 보존할 외부 계약을 명시한다: 출력·오류·순서·부작용·직렬화·공개 경로·인증/권한·자원 특성. 단순 취향이나 미래 확장 추측으로 전면 재작성하지 않는다. 실제 호출자/테스트/사용자 문서를 읽고 변경 경계를 정한다.
2. 기존 테스트/실행 증거로 baseline을 파악한다. 없으면 승인 범위에서 characterization 사례를 준비한다. 기존 결함을 고치는 동작 변경은 분리하여 승인을 확인한다. 원치 않는 동작까지 조용히 바꾸고 “리팩터링”이라 하지 않는다.
3. 추가 전에 삭제/단순화 가능성을 본다. 기존 패턴을 재사용하며 needless abstraction·의존성·wrapper를 만들지 않는다. 컴파일 코드에서 불필요 allocation/copy/computation을 피한다. 영구 API 이행은 모든 호출자/설정/문서를 함께 바꾸고 요청 없는 shim/alias를 남기지 않는다.
4. 파일 소유권을 지켜 작게 일관된 변경으로 진행한다. 사용자의 동시 변경을 덮지 않는다. 이번 변경으로만 죽은 코드·주석은 제거하되 무관한 정리를 섞지 않는다. 영구 변경은 기존 문서/변경 기록에 반영한다.
5. 기존 필수 DoD와 영향 동작의 동등성을 [verify](../verify/SKILL.md)로 확인한다. 통합 뒤 coordinator가 검증하도록 배정했다면 중간 실행 없이 필요한 명령/미검증을 보고한다. 테스트 삭제·assertion 축소·새 억제 규칙으로 동등성을 주장하지 않는다. 성능 동등/개선 주장은 동일 조건 실측 없으면 미측정으로 남긴다.
6. 실행 지침 Markdown·installer/updater·권한/CI 구조 변경도 경계 변경 가능성을 검토한다. 관련하면 [security-review](../security-review/SKILL.md) 근거를 준비한다. 추출·이동이 보안/검증 책임을 잃지 않았는지 호출 경로 전체를 확인한다.

## 반환

원래 문제, 보존한 계약, 바뀐 구조/호출자, base/head/dirty identity, 동등성 증거와 미검증, Testing/Risk/How to revert, `context_end`를 기존 보고에 기록한다. 자기 검사를 독립 리뷰로 기록하지 않는다. 별도 승인 없는 commit/push/PR/설치/발송은 실행하지 않고 활성 run의 coordinator에게 다음 gate를 반환한다.
