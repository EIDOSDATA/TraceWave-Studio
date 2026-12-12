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

기계 목록의 `working_tree_sha256`은 줄바꿈까지 포함한 작업 트리 바이트로 계산한다. 승인 원문의 해시는 LF 정규화 후 비교한다. 같은 바이트가 여러 출처나 이력에서 쓰이면 각 경로를 유지한다. PDF의 열람·추출 범위와 출처 확인 사항은 [참고자료 분류](05_참고자료분류.md)와 [분석 검토](../11_검토기록/05_해석과_참고자료_검토.md)에 있다.

## 갱신과 검사

저장소의 `Code`에서 PowerShell 7로 실행한다. 아래 예시는 [Windows 빌드 절차](../../Code/README.md#windows-네이티브-preview-빌드)에서 설정한 `$core`를 사용한다. 구현 감사를 다시 만들 때는 임시 경로에서 재현성까지 확인한다. 기존 감사 보고서는 유지한다.

```powershell
$auditReport = Join-Path ([IO.Path]::GetTempPath()) ('tracewave-audit-' + [guid]::NewGuid() + '.json')
$catalogDate = [TimeZoneInfo]::ConvertTimeBySystemTimeZoneId([DateTime]::UtcNow, 'Korea Standard Time').ToString('yyyy-MM-dd')
pwsh -NoProfile -File native/audit-implementation.ps1 -Core $core -Report $auditReport
pwsh -NoProfile -File native/audit-implementation.ps1 -Core $core -Report $auditReport -Check
pwsh -NoProfile -File native/catalog-documents.ps1 -Date $catalogDate
pwsh -NoProfile -File native/check-documents.ps1
pwsh -NoProfile -File native/check-approved-screens.ps1
```

- **목록**은 검수일의 한국 날짜로 갱신한다. `-OutputDirectory`를 지정하면 원본을 유지하면서 별도 폴더에 결과를 쓸 수 있다. 집계와 기계 목록 자체는 집계 대상에서 제외한다.
- **문서 검사**는 현행 Markdown의 로컬 경로, 전환도의 DrawIO·SVG 라벨과 연결, PNG 크기, 승인 사본 27개의 정규화 해시를 확인한다. 보관 원문의 상대 경로는 당시 구조를 유지한다. 바뀐 절로 이동하는 링크와 외부 주소는 별도로 확인한다.
- **시안 검사**는 승인된 84개 시안과 보존한 검증 자료를 대조한다. 실제 GPUI 조작과 접근성은 [화면별 검수표](../07_검증/433_윈도우_승인_시안_대조.md)에서 추적한다.
- **구현 감사**의 `-Check`는 현재 문서·코드와 실행 파일의 공개 응답으로 같은 보고서를 재현하는지 확인한다. 기능별 수용은 [실행 증거](../07_검증/README.md)로 판단한다.
