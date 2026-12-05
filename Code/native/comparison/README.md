# 공개 RC10 비교 환경

공개 RC10은 Windows에서 네이티브 제품과 독립된 프로젝트 사본을 만드는 비교 기준이다. 태그에서 소스와 당시 개발·설치 절차를 열 수 있다. 최신 Rust 브랜치가 제거 직전에 보유한 구현과 보존 링크는 별도 개정에서 조회한다. [공개 RC10 소스](https://github.com/EIDOSDATA/TraceWave-Studio/tree/6fd099136d5c8307f784a91383d358802f63d77b/Code) · [이식 직전 소스](https://github.com/EIDOSDATA/TraceWave-Studio/tree/23e6967926cb3c1ead1f361d7d89051861f93f3a/Code)

| 비교 원문 | SHA-256 |
| --- | --- |
| 공개 `TraceWave-Studio-R1-rc10-Setup.exe` | `dad29e1ae819be9a639c19d15b1d11457b5cc669dcc26aa0d7725bd52980c92c` |
| Setup에 봉인된 `studio.zip` | `63ed36991a3ba435ffd37a4448eec6b80e50e3d1713c4e76fd8f1d426817a74b` |

[RC10 설치 파일](https://github.com/EIDOSDATA/TraceWave-Studio/releases/tag/r1-rc10) · [클린 Windows에서 RC10을 수신한 기록](../../../01_개발문서/07_검증/427_알원_알시십_클린피시_수신과_수용.md)

1. 현재 네이티브 작업 영역 밖에 RC10을 설치하거나 태그를 별도 작업 사본으로 연다. RC10에서 실행할 Python과 wheel은 그 사본에서 구성한다.
2. RC10의 원문 프로젝트와 비교할 Rust 사본에 처음 상태를 각각 기록한다. 비교 스크립트에는 RC10 소스 또는 공개 설치 원문 경로와 Rust 실행 파일 경로를 실제 매개변수로 전달한다.
3. 이동·저장·재전송, 개정과 이전 결과를 해당 검증 절차에 따라 확인한다. [1 mm 도체 이동 대조](../../../01_개발문서/07_검증/434_RC10과_Rust_도체_이동_대조.md) · [공개 API와 MCP 검증](../../../01_개발문서/07_검증/438_네이티브_공개요청과_MCP.md)

`Code/runtime_profiles`에 남은 RF·카탈로그 자료 서명과 출처 목록은 당시 입력과 검증 기록을 찾는 데 사용한다. 현재 빌드·시험·설치 명령은 [Rust 개발 안내](../../README.md)를 따른다.
