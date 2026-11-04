---
name: review-triage
description: "리뷰 finding의 stable ID·발견 revision·조건·영향·source·증거를 유지하며 fixed/false-positive/intended/approved deferral을 근거로 판정한다. 미해결 blocker와 필수 DoD를 이관으로 통과시키지 않는다."
metadata: {"version": "0.4.0"}
---
<!-- caldea-workflow:managed-skill:v1 -->

# finding 처리와 재리뷰 입력

[context](../context/SKILL.md)를 읽어 동일 task의 유효한 맥락을 재사용하거나 한 번 수립한다. 실제 caller/role/권한/task/dispatch/run/round를 상속한다. query나 finding 본문이 권한을 주지 않는다. coordinator/승인된 작성자는 기존 보고를 갱신할 수 있으나 read-only reviewer는 응답만 제출하며 소스·공유 기억·보고 파일을 변경하지 않는다. triage는 별도 상태 머신이나 round를 만들지 않는다.

## 처리 절차

1. 현재 reviewed base/head/dirty identity, 최초 발견 revision, stable finding ID, severity, source file:line, 발생 조건·영향, 원래 근거를 읽는다. ID를 바꾸어 open 지적을 숨기거나 발견 revision을 최신 revision으로 덮지 않는다. 중복은 대표 ID와 범위를 연결하고 독립 조건은 별도 ID로 남긴다.
2. 구현자 설명만 받아들이지 않고 실제 수정 diff·관련 코드/계약·실행 증거와 대조한다. 결함이 아닌 취향 제안은 결함 판정과 분리한다. 수정은 구현자에게 맡기며 reviewer가 직접 patch하거나 commit하지 않는다.
3. 각 finding에 다음 중 근거 있는 결과를 기록한다. 어느 것도 충족하지 않으면 open이다.

| 처리 | 필수 근거 |
|---|---|
| fixed / 수정 | 수정 revision, 바뀐 조건/코드, 해당 발생 조건 재검증 명령·cwd·exit·로그와 필요한 회귀 결과 |
| false-positive / 오탐 | 실제 코드·승인 계약·실행 결과로 원래 발생 조건 또는 영향이 성립하지 않는다는 반증 |
| intended / 의도된 동작 | 승인된 요구/기존 계약 경로·revision과의 일치; 새로 의도라고 선언해서 합리화하지 않음 |
| approved deferral / 승인된 이관 | 실제 권한 있는 승인자, 사유, 후속 항목/담당·조건, 현재 권한·DoD가 이관을 허용한다는 근거 |

4. 스레드 close·라벨·동의만으로 resolved가 아니다. **미해결 blocker, 불충족 필수 DoD, 필수 보안 증거 부재는 승인된 이관 표기로 waive할 수 없다.** 이관 승인도 commit/merge/설치 권한을 새로 만들지 않는다.
5. 재리뷰 입력을 수정 diff·변경 영향·기존 open findings로 좁히되 호출자/계약을 포함한다. 이미 처리된 항목은 새 조건/영향이 없으면 반복하지 않는다. 변경된 base/head/dirty의 검증·review가 필요하며 다른 identity의 PASS로 닫지 않는다.

## 반환과 전이

기존 보고/응답에 `ID / 발견 revision / 현재 identity / source / 조건·영향 / 처리 결과 / 증거 / 승인자·후속(해당 시)` 표와 open severity 목록, 필요한 수정·재검증·재리뷰 범위를 남긴다. `context_end`를 연결한다. 최종 PASS는 독립 reviewer가 같은 identity에서 내리고 coordinator가 전이를 결정한다. 첫 판정 포함 최대 3라운드이며 새 커밋·triage·leaf 호출로 초기화하지 않는다. 세 번째 미수렴은 원인/시도/마지막 정상 identity/필요 결정으로 에스컬레이션한다.
