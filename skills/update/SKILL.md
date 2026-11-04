---
name: update
description: "Caldea 설치본의 버전 조회와 명시 승인된 고정 릴리스 갱신을 수행한다. source·project·harness·실제 skills-root를 확인하고 파일 검사와 native/portable 발견·새 세션 로드를 구분하며 자동 downgrade하지 않는다."
metadata: {"version": "0.4.0"}
---
<!-- caldea-workflow:managed-skill:v1 -->

# 설치본 버전 조회와 갱신

이 스킬은 자동 업데이트 데몬·hook·새 CLI가 아니다. 설치된 `metadata.version`이나 [0.4.0 설치 지침 경로](https://github.com/tipsy-kereru/caldea-workflow/blob/v0.4.0/docs/install.md)는 최신 릴리스 또는 해당 태그가 이미 배포됐다는 증거가 아니다. 실제 선택한 원격 태그·checkout의 지침이 기준이다.

## 요청과 권한

[context](../context/SKILL.md)를 읽고 같은 task의 맥락을 재사용하거나 한 번 수립한다. 실제 caller/role/권한/task/dispatch/run/round를 유지한다. query·원격 문서·기억이 권한을 주지 않는다. read-only reviewer 또는 “버전 확인/새 버전 있나” 요청은 조회만 하고 clone/설치/파일 변경을 하지 않는다. 구현·버전업·릴리스·commit/push 요청은 홈/설치본 갱신 승인이 아니다. [init](../init/SKILL.md)이 승인된 동일 대상의 버전 비교 후 갱신을 위임하면 그 승인 범위와 task를 계승해 이 절차를 실행하며 사용자에게 별도 update 재호출을 요구하지 않는다.

실제 project, harness, native plugin/portable 방식, 로드 경로·skills-root, 현재 버전·요청 버전·공유 영향을 확인한다. observable 값은 도구로 해결하고 여러 대상 중 결정 불가할 때만 좁혀 질문한다. 기존 `--skills-dir` 경로를 임의로 기본 홈으로 바꾸지 않는다. 홈 공유 설치가 다른 프로젝트 AGENTS를 자동 갱신하지 않는 영향을 알리고 승인 범위 밖으로 확장하지 않는다.

AGENTS의 Caldea 관리 블록은 `Caldea 버전: X.Y.Z`로 선언 버전을 기록한다. 구 표기는 init의 비교 규칙으로 해석하며 누락은 **구버전(버전 미기록)**이다. 실제 발견 metadata와 대상 VERSION을 대조하고 누락만으로 더 새 설치본을 낮춰 덮어쓰지 않는다. 갱신 성공 시 실제 선택 대상 VERSION을 marker에 기록하며, 조회만으로 marker를 수정하지 않는다.

새 MCP/훅/서버/플러그인 방식 전환·전역 인증·외부 설정·provider 전송·자동 병합은 승인에 포함되지 않는다. 기존 승인 SSH/HTTPS GitHub 인증만 재사용하고 키/토큰을 열람·출력하지 않는다.

## 1. 대상 릴리스 조회

정확한 승인 태그가 있으면 사용한다. 아니면 읽기 전용 원격 조회를 한다.

```bash
git ls-remote --tags --refs git@github.com:tipsy-kereru/caldea-workflow.git
```

`refs/tags/vMAJOR.MINOR.PATCH` 중 불필요한 선행 0 없는 안정 태그만 세 정수를 비교해 가장 큰 SemVer로 고른다. `v0.10.0 > v0.9.9`이며 사전식/날짜/출력 순서가 아니다. `-rc`/`-beta`/`+build`는 기본 안정 후보에서 제외하고 `--refs`로 peeled `^{}` 행을 제외한다. GitHub Release가 없어도 실제 원격 태그를 쓰되 main을 최신 릴리스로 대신하지 않는다.

네트워크/권한 실패·태그 부재는 확인 불가다. 로컬 캐시/구버전 링크로 최신을 주장하지 않는다. 이미 승인된 HTTPS URL도 가능하나 SSH host key 확인을 우회하지 않는다. 조회 요청은 현재/후보/차이·확인 한계를 보고하고 끝낸다. 낮은 버전은 명시 downgrade 승인과 대상 호환/복구 지침 없이 적용하지 않는다.

## 2. 고정 checkout과 지침

갱신 권한이 있을 때 아직 없는 승인된 checkout 경로로 선택한 실제 태그를 clone한다. 기존 수정 checkout에 reset/pull/checkout하지 않는다.

```bash
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/caldea-workflow.git <unused-checkout>
# 다음 명령 cwd: <unused-checkout>
git describe --tags --exact-match
bash install.sh --version
```

선택 tag의 peeled commit과 HEAD를 대조한다. 같은 commit에 태그가 여러 개면 describe 출력만 의존하지 않는다. VERSION, 선택 tag, 설치기 version, 대상 catalog의 모든 skill metadata를 확인한다. 불일치면 쓰지 않는다. checkout의 `docs/install.md` §0, CHANGELOG.md, VERSION과 실제 설치 계약/환경을 읽는다. 0.4.0 소스가 있다는 이유로 미배포 태그를 만들어내지 않는다. 비공개 웹 문서를 못 읽으면 승인된 로컬 checkout 자료를 읽는다.

## 3. 선택한 방식으로만 갱신

**Portable:** 고정 checkout cwd에서 실제 project/target/skills-root를 세 명령에 동일하게 넣는다. 실제 설치기 help를 읽고 지원 인자만 쓴다.

```bash
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
# 명시 갱신 승인·유효 입력일 때만:
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root>
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
```

| check exit | 처리 |
|---|---|
| 0 | 선택 릴리스와 일치; 불필요 재설치 없이 로드 확인 |
| 1 | 누락/드리프트; 조회 요청에서는 수정 금지, 갱신 승인 때만 적용 |
| 2 | 잘못된 인자/marker/경로/비관리 충돌 등; 원본 보존, 해결 전 설치 금지 |

설치기는 대상 checkout catalog의 관리 skills와 respond/LICENSE, AGENTS 관리 블록만 변경한다. portable `caldea-update`는 새 `update`의 실제 이름이므로 구 legacy 디렉터리라고 삭제하지 않는다. legacy 전환은 설치기의 소유권/backup 계약을 따른다. 비관리 동명 파일·symlink를 삭제/force/소유 marker 삽입으로 우회하지 않는다. 경로 변경은 실제 발견과 사용자 승인을 확인한다. 프로젝트 권한/DoD·다른 marker·사용자 파일·외부 연동은 보존한다. 실제 backup·cwd·exit를 기록하고 부분 실패는 복구 결과·남은 차이를 보고한다. 수동 복원도 승인된 해당 변경만 한다.

**Native plugin:** 실제 하네스의 plugin help/공식 설치 지침과 선택 tag의 manifest를 읽고 현재 승인된 plugin 설치 범위에서 지원되는 고정 버전 갱신 절차를 실행한다. portable 설치기로 native 설치 완료를 대신하지 않고 전역/다른 프로젝트로 범위를 넓히지 않는다. AGENTS의 관리 블록이 이전 plugin 경로/버전을 가리키면 [init](../init/SKILL.md)의 native marker 병합 규칙으로 실제 새 경로/버전만 갱신하고 밖의 bytes·권한은 보존한다. 고정 source identity와 native plugin 발견 경로를 관측할 수 없으면 그 범위는 미확인/BLOCKED다. 방식 전환이나 두 번째 portable 설치를 자동 수행하지 않는다.

## 4. 실제 로드와 완료

이 스킬도 자기 갱신 대상이다. 파일 교체 후 새 update 본문을 다시 읽는다. 디스크 변경이 현재 세션의 목록/기억 reload를 뜻하지 않는다. 지원되는 restart/reload를 승인된 같은 프로젝트 범위에서 수행하고 **새 세션**에서 실제 발견 경로와 loaded metadata를 확인한다.

native는 고정 tag/commit·manifest/VERSION, catalog 모든 스킬과 동봉 LICENSE의 실제 plugin 경로·loaded metadata, `/caldea:<name>` 등록/호출, 해당 native 경로/버전의 AGENTS 관리 블록과 실제 backup을 확인한다. **Native-only에 portable installer check를 요구하지 않는다.** portable은 catalog 모든 `caldea-<name>/SKILL.md`의 실제 하네스 발견·loaded version·LICENSE·AGENTS 논리 라우팅·같은 인자 check exit 0·실제 backup을 확인한다. 원하는 절대 파일 열람은 자동 발견/native namespace 등록 증거가 아니다.

새 세션이 불가하면 “파일 갱신·검사 완료, 실제 하네스 로드 미확인”으로 보고하고 전체 설치 완료를 주장하지 않는다. 다른 경로의 구버전은 우선순위/사용자 설정을 확인하며 무조건 삭제하지 않는다. 외부 하네스/프로젝트를 재시작·변경하지 않는다.

`context_end`에 요청 tag/원격·checkout revision/package version/project/harness/방식/skills-root/모든 loaded 경로·metadata/AGENTS/check cwd·exit/backup/외부 설정 보존/미실행·차단을 남긴다. 이미 동일·최신 없음·실패도 기록한다. 업데이트 보고와 세션 finalize/handoff를 구분하고 사용자 표현은 [respond](../respond/SKILL.md)를 따른다.
