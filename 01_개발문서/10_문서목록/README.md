# 문서 전수 목록과 경로 대응

현재 개발 문서는 모두 [01_개발문서 안내](../README.md)에서 찾는다. 기존 00~25 현행 편집본도 분야별 폴더에 배치했고 승인 당시 사본은 12_보관이력/01_승인기준선에 둔다.

| 목록 | 내용 |
| --- | --- |
| [기존 설계 번호별 분류](04_기존설계분류.md) | 현행 편집본과 승인 당시 원문을 각각 연결 |
| [참고 자료 분류](05_참고자료분류.md) | 원문/논문/제조 자료/추출/수집 감사의 역할 |
| [전수 파일 집계](03_문서집계.md) | 분류별 수량과 동일 바이트 그룹 |
| [기계 목록](02_문서목록.json) | 경로/분류/검토 수준/크기/작업트리 SHA256 |
| [이전 경로 대응](01_이전경로대응.json) | 과거 Code/docs 및 기존 01_개발문서 루트 경로의 현재 위치 |
| [문서 정비와 인계 검토](../11_검토기록/08_문서정비와_인계검토.md) | 현행 실행 목록의 정리와 이전 문서 정비 근거 |

R1 제품 복원은 [제품 재현](../03_제품_재현_안내.md), SDL 비교 시제품 실행은 [시제품 빌드](https://github.com/EIDOSDATA/TraceWave-Studio/blob/23e6967926cb3c1ead1f361d7d89051861f93f3a/Code/ui/prototype/README.md), GPUI 개발은 [GPUI 기술 구성](../03_아키텍처/01_소프트웨어_아키텍처.md#gpui-stack) 및 [GPUI 이식 순서](../09_개발계획/07_현행버전_완료후_리팩토링.md#지금-이어갈-작업)에서 시작한다. 옛 `Code/docs` 경로는 위의 이전 경로 대응표에서, 당시 코드와 실행 자료는 각 기록의 Git 개정에서 찾는다.

기계 목록의 working_tree_sha256은 현재 파일 바이트이며 승인 manifest의 LF 정규화 hash나 Git blob hash와 다르다. 같은 바이트라도 출처/이력 역할이 다르면 자동 삭제하지 않는다. PDF 파일 목록을 만들었다는 사실은 전 페이지 기술 내용 검토가 아니다. 알려진 출처 문제는 [분석 검토](../11_검토기록/05_해석과_참고자료_검토.md)에 유지한다.

## 갱신과 검사

현재 문서 목록 생성, 링크, 승인 기준선과 시안 검사 및 구현 감사는 `Code`에서 PowerShell 7로 실행한다. Git이 추적한 참고 자료와 실행 기록, 현행 개발 문서와 편집기 안내를 읽는다. `-OutputDirectory`를 지정하면 목록 사본을 별도 폴더에 쓴다. 목록 기준일은 검수 당일의 한국 날짜를 쓴다. `$core`는 현재 빌드의 `tracewave-core`이고 `$auditReport`는 현행 JSON의 출력 경로다. 날짜별로 보관한 검증 기록은 보존한다.

```powershell
$catalogDate = [TimeZoneInfo]::ConvertTimeBySystemTimeZoneId([DateTime]::UtcNow, 'Korea Standard Time').ToString('yyyy-MM-dd')
pwsh -NoProfile -File native/audit-implementation.ps1 -Core $core -Report $auditReport
pwsh -NoProfile -File native/catalog-documents.ps1 -Date $catalogDate
pwsh -NoProfile -File native/check-documents.ps1
pwsh -NoProfile -File native/check-approved-screens.ps1
```

문서 검사는 현재 Markdown 로컬 링크, DrawIO/SVG 라벨과 연결, PNG 크기 및 승인 사본 27개의 정규화 hash를 확인한다. 보관 원문의 당시 상대 경로는 수정하지 않고 현재 링크 검사에서 제외한다. 외부 URL 최신 상태/모든 렌더러의 heading fragment/native DrawIO 왕복/제품 GUI/RF 수용은 이 검사의 범위가 아니다. 구현 감사는 같은 `$core`와 보고서 경로에 `-Check`를 지정해 다시 실행한다. 해당 개정의 코드·문서 입력과 실행 파일의 공개 응답이 보고서와 일치해야 통과한다.
