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

R1 제품 복원은 [제품 재현](../03_제품_재현_안내.md), SDL 비교 시제품 실행은 [시제품 빌드](../../Code/ui/prototype/README.md), GPUI 개발은 [GPUI 기술 구성](../03_아키텍처/01_소프트웨어_아키텍처.md#gpui-stack) 및 [GPUI 이식 순서](../09_개발계획/07_현행버전_완료후_리팩토링.md#지금-이어갈-작업)에서 시작한다. 옛 `Code/docs` 경로는 위의 이전 경로 대응표에서, 당시 코드와 실행 자료는 각 기록의 Git 개정에서 찾는다.

기계 목록의 working_tree_sha256은 현재 파일 바이트이며 승인 manifest의 LF 정규화 hash나 Git blob hash와 다르다. 같은 바이트라도 출처/이력 역할이 다르면 자동 삭제하지 않는다. PDF 파일 목록을 만들었다는 사실은 전 페이지 기술 내용 검토가 아니다. 알려진 출처 문제는 [분석 검토](../11_검토기록/05_해석과_참고자료_검토.md)에 유지한다.

## 갱신과 검사

현재 저장소의 목록 갱신 명령은 Code 디렉터리에서 실행하며 Windows x64 CPython 3.12와 Git을 사용한다. 최종 이식에는 Rust 또는 C/C++로 목록 생성과 링크/시안/승인 해시 검사까지 옮겨 새 빌드 환경에서 Python 없이 재현하는 작업이 포함된다. 이식 기간에는 동일 입력으로 기존 도구와 새 도구의 목록 및 판정 결과를 대조한다. 감사 입력을 바꿨으면 먼저 `py -3.12 -X utf8 tools/build_implementation_audit.py`로 생성한 변경을 확인한다. 목록 기준일은 검수 당일의 한국 날짜를 쓴다. 체크 결과는 콘솔에서 확인하며 날짜별로 보관한 검증 기록은 보존한다.

```powershell
$catalogDate = [TimeZoneInfo]::ConvertTimeBySystemTimeZoneId([DateTime]::UtcNow, 'Korea Standard Time').ToString('yyyy-MM-dd')
py -3.12 -X utf8 tools/build_implementation_audit.py --check
py -3.12 -X utf8 tools/documentation/catalog_documents.py --date $catalogDate
py -3.12 -X utf8 tools/documentation/check_documents.py
```

문서 검사는 현재 Markdown 로컬 링크, DrawIO/SVG 라벨과 연결, PNG 크기 및 승인 사본 27개의 정규화 hash를 확인한다. 보관 원문의 당시 상대 경로는 수정하지 않고 현재 링크 검사에서 제외한다. 외부 URL 최신 상태/모든 렌더러의 heading fragment/native DrawIO 왕복/제품 GUI/RF 수용은 이 검사의 범위가 아니다. 구현 감사 --check는 해당 코드/문서 개정의 입력 hash와 일치해야 하며 미커밋 제품 변경이 있으면 게시 기준 생성물과 달라질 수 있다.
