# 네이티브 SQLite 카탈로그 읽기 검수

Windows 11 Pro x64에서 공식 공개 RC10의 격리 비교 환경으로 원본 자료 패키지의 SQLite 인덱스를 만들었다. 카탈로그 ID는 `catalog:28b81a2a83c358bb5d62e7d03f99ab7008cc1561b19cd04689e112443c78d733`이었다. 원본 정규 해시 `069cdc67cb3259313cfcd2701c4b2c45abb5cfa4d9ba960e5e298b44124edf6d`와 인덱스의 파일 해시 `b39eee421244e67369bfc0eac5e0639b03a24e88732b419597a410a8723e85b0`를 기록했다.

Rust와 공개 RC10의 읽기 구현을 같은 파일에서 대조했다. 출처 1,756건, 제품 1,058건의 모든 페이지를 순회했고 전체 페이지 DTO, 안정 ID 순서, 검색 결과, 발행자 및 로컬 가용성, 원문 해시를 비교했다. 각 개체의 첫 원문을 13문자씩 재구성해 해시가 일치했다. 검색에서 `%_`는 리터럴로 처리했다. 비교 이후 SQLite 파일 해시가 유지됐다.

Rust가 번들 SQLite를 사용해 읽기 전용 트랜잭션에서 카탈로그 개정과 페이지를 결합한다. 별도 JSON-RPC와 MCP 프로세스가 같은 한글·이모지 원문 조각을 반환했으며 기존 개정과 다른 ID로 후속 페이지를 요청하자 `E_CONFLICT`가 반환됐다. 시험용 SQLite 파일도 두 조회 전후에 바이트가 같았다.

- CLI는 `tracewave-core catalog <SQLite 파일> status` 또는 `tracewave-core catalog <SQLite 파일> search|get <입력 JSON>`을 사용한다.
- 공개 JSON-RPC와 MCP의 `catalog.status`, `catalog.search`, `catalog.get`은 실행 설정 `TRACEWAVE_CATALOG`에서 인덱스 파일을 얻는다. 조회의 context는 빈 객체다.
- 격리한 공개 RC10 비교 환경에서 `Code/native/comparison/rc10_catalog.py <tracewave-core.exe> <SQLite 파일>`로 대조를 재현한다.

## 관측치, 적층 및 제조사 원문

같은 인덱스에서 관측치 57,340건, 적층 2,941건, 제조사 템플릿 3,399건·구성 46,971건·증거 34건을 더 읽었다. 출처와 제품을 포함한 일곱 개체 총 113,499건의 전체 페이지와 DTO가 공개 RC10과 일치했다. 개체별 첫 원문의 Unicode 조각을 모두 재구성하고 SQLite에 기록한 SHA-256과 대조했다. 10 GHz Dk의 유효 구간 포함 검색과 Df의 명시 주파수 검색, 4층 및 제조사 원문이 있는 적층 필터도 비교했다.

## GPUI 제조업체 자료 창

Windows GPUI 본창에서 제조업체 자료 창을 열고, 적층 탭의 UI Automation 이름과 역할을 검사했다. 검색어와 발행 업체에 `JLCPCB`를 입력해 2,466건을 조회했다. 첫 적층의 원문 JSON, 저장 ID `stackup:0013a873c9efe15d972c6d982a78dd9b2aa58b2d94155c0f2a45db134f9fed1f`, SHA-256 `2b15173643d764e854b8b6e79e883208d0b917c82f9ed7f6542f7397f2064955`를 읽었다. 다음 페이지로 이동했고 창을 닫았을 때 본창 메모가 초점을 받았다. 프로젝트 상태 및 SQLite 파일의 SHA-256이 조회 전후 같았다. GPUI의 일반 시험 두 건도 통과했다.

다음은 후보를 층과 연결에 넘기는 동작, 사용자가 고른 원문과 직접 입력의 프로젝트 보존, 네이티브 인덱스 생성이다. [이식 계획](../09_개발계획/07_현행버전_완료후_리팩토링.md)
