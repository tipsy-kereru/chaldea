## Why

<사용자 목표·관측 가능한 결과·승인 범위>

## Changes

<동작 변경·호출자 이행·제외 범위>

## Testing

| 명령/동작 경로 | cwd/환경 | exit/관측 결과 | head/base/dirty identity | 증거 |
|---|---|---|---|---|
| <실제 실행> | <값> | <값> | <값> | <경로/ID> |

미실행·실패·필수 CI/사람 승인·native load 미확인: <실제 상태>. 로컬 테스트 성공을 실제 기능 실행이나 원격 병합 차단 증거로 바꾸지 않는다.

## Risk

<영향 범위·신뢰 경계·조건부 보안 검토 결과·필요한 사람 승인/승인자/대상 revision>

저위험·AI PASS가 commit/push/배포/병합 권한을 만들지 않는다.

## How to revert

<관측 신호·중단/복구 발동 조건·책임자·복구 대상/방법·복구 검증>

설치/갱신이면 실제 파일·백업·스킬 루트·하네스 로드 상태까지 적는다. 소스 revert만으로 설치 상태 복구를 주장하지 않으며 명시 승인 없는 다운그레이드·파괴적 롤백을 하지 않는다.

## Review

<reviewed head/base/dirty identity·round·verdict·finding ID별 처리 근거·미해결 항목>

이 템플릿은 선택 자료다. 설치기는 대상 프로젝트의 PR 템플릿·REVIEW·CI·CODEOWNERS를 덮어쓰지 않는다.
