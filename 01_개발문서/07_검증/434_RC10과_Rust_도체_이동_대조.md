# 공개 RC10과 Rust 코어의 도체 이동 대조

2026-12-04 KST에 Windows 11 Pro x64 빌드 26300에서 실행했다. Rust 1.100.0 MSVC, Cargo 1.100.0, Rust 동봉 LLD와 xwin 0.10.0으로 받은 Microsoft CRT·Windows SDK 라이브러리를 사용했다. 공개 RC10 비교에는 별도 Python 3.12 가상환경과 RC10의 고정 조건인 NumPy 2.5.4, h5py 3.16.0을 사용했다.

공개 설치 파일의 SHA-256 `dad29e1ae819be9a639c19d15b1d11457b5cc669dcc26aa0d7725bd52980c92c`를 대조한 뒤 내부 묶음에서 소스 개정 `6fd099136d5c8307f784a91383d358802f63d77b`의 stdio 서비스를 실행했다. 이 시험의 비교 경계는 RC10의 공개 JSON-RPC와 Rust 코어 직접 호출이다. [공개 릴리스](https://github.com/EIDOSDATA/TraceWave-Studio/releases/tag/r1-rc10)

## 저장과 이동

- 처음 두 끝점은 `(1, 2)`, `(10, 2)` mm이며 도체 ID는 `00000000-0000-0000-0000-000000000003`이다. 원본에는 동박 폭 0.5 mm, 사용자 입력 상태, 최초 좌표의 출처와 미정 물성값을 포함했다.
- RC10에서 만든 같은 초기 저장 원본을 Rust 코어가 별도 한글 경로에 생성했다. 독립 실행의 공통 최초 개정은 `7c2bd15f-8c3b-430e-968a-6ea9aac897e1`, 원본 SHA-256은 `b079c44e1b2e46626a9db64e382fdb4029c6ba5479055cfceca97f502c8c243c`였다.
- RC10 서비스 프로세스를 재시작하고 Rust 코어의 프로젝트 핸들을 닫아 다시 열었다. 두 환경의 저장 개정에서 두 끝점은 `(2, 2)`, `(11, 2)` mm였다. RC10 좌표의 SI 절대 허용오차는 `1e-15 m`였으며 Rust 저장값의 float64 표현은 RC10과 같았다.
- 최초 요청의 키와 본문을 다시 보내자 각 환경에서 기존 영수증이 그대로 반환됐다. 두 환경 모두 최초 개정을 부모로 한 저장 개정 한 건을 만들었다. RC10 저장 개정은 `855e3891-dbae-46fd-960e-56ee16a6d910`, Rust는 `4faa5d7b-9997-40a8-a251-ac3c0cce5b23`이었다. 새 개정 UUID와 수정 시각을 대응시킨 뒤 원본 전체의 정규 바이트, 내용 해시, 영향 도체 ID를 대조했다. RC10 봉인 스냅샷과 Rust 이전 개정에서 이동 전 원본도 읽었다.
- Rust 자동 시험에서 두 번째 기록자, 기존 경로 덮어쓰기, 같은 키에 다른 이동량과 새 키에 오래된 기준 개정을 각각 거절했다. 저장 상태와 개정 파일 수는 그대로였다.

## 과거 복소 자료

초기 개정에 가져온 합성 Touchstone은 1 GHz의 `0.125−0.25j`와 2 GHz의 `−0.375+0.5j`를 포함한다. RC10의 `network.get`은 재시작과 이동 전후 같은 S11 페이지를 반환했다. Rust 코어는 별도 사본의 최초 개정과 이동 후 개정에서 같은 봉인 참조로 정규 데이터의 주파수·실수부·허수부를 읽었다. Touchstone 원문, 정규 JSON, HDF5 파일의 바이트 수와 SHA-256을 대조했다. 당시 시험은 HDF5 파일의 바이트와 해시까지 확인했다. 이후 HDF5의 수치와 실제 해석을 별도로 대조했다. [정규 HDF5 배열 검수](438_네이티브_공개요청과_MCP.md#정규-hdf5-자료형과-배열-검증) · [Windows openEMS 실행](440_네이티브_openEMS_두포트_검증.md)

| 파일 | 바이트 | SHA-256 |
| --- | ---: | --- |
| Touchstone 원문 | 83 | `8b402d2c10b330dadb53b270073b7c42aa6dc8a3f72302fc4d5554ad86ea1d83` |
| 정규 복소 데이터 | 2687 | `2d6c09471fb6eb45b4305f3dd1ff518ee64c5b252baed9026683af54a5a4d01e` |
| 정규 HDF5 | 11617 | `3ca0999a61311d38c9e60f8e644d0a3cacc1823afba0cc2c03f3c5d0d8771f2d` |

## 재현

저장소 루트에서 네이티브 초기 개정 및 저장·재열기 시험을 실행한다.

```powershell
cargo test --locked --manifest-path Code/native/Cargo.toml
```

RC10과 대조할 때는 해시를 대조한 공개 설치 파일의 `studio.zip` 리소스를 풀고 `$rc10Code`를 그 안의 `Code` 경로로 지정한다. `$rc10Python`은 고정 NumPy·h5py를 설치한 비교 전용 Python, `$caseRoot`는 아직 존재하지 않는 시험 경로다. 공개 RC10에서 비교 자료를 새로 생성할 때마다 새 `$caseRoot`를 사용한다. 이미 획득한 자료로 [Rust 대조 시험](../../Code/native/tests/rc10/conductor.rs)을 반복할 때는 기존 폴더를 그대로 지정한다. Rust는 매번 임시 프로젝트를 만들고 입력 폴더에 쓰지 않는다.

```powershell
$env:PYTHONPATH = Join-Path $rc10Code 'src'
& $rc10Python -X utf8 Code/native/comparison/rc10_move.py $rc10Code $caseRoot
$env:TRACEWAVE_RC10_EVIDENCE = $caseRoot
cargo test --locked --manifest-path Code/native/Cargo.toml public_rc10 -- --ignored --nocapture
```

보존한 [초기 개정 입력](../../Code/native/tests/fixtures/initial.json)은 고정 정규화 및 저장 시험용이다. 독립 대조 때에는 RC10의 새 초기 개정과 결과 파일을 비교 스크립트에서 다시 획득한다. B0 ZIP은 자료 유실로 종료했다.

<a id="이어갈-작업"></a>

## 후속 검수

2026-12-13 KST에는 위에 보관한 공개 RC10 산출물의 독립 사본을 사용해 Rust에서 두 번 대조했다. 공통 최초 개정에서 X를 1 mm 옮겨 각각 `4c7c755e-03bb-43d1-b11a-11b0fa81c7e5`와 `c1250868-05a0-407d-b9d7-80c47624d8a8`로 저장했다. 매번 재열기·재전송 후에도 끝점은 (2, 2)와 (11, 2) mm였다. 개정 파일 수는 각 2개였고 같은 요청의 영수증과 이전 S11 자료가 유지됐다. [전체 Rust 시험과 입력 보존](441_Windows_네이티브_빌드_시험.md#rc10-고정-자료로-실행한-rust-전체-회귀)

이 사례는 0.6 원본의 독립 선형 도체를 사용했다. 이후 Windows GPUI의 두 창에서 입력·초점을 확인하고, 실행 취소·다시 실행과 JSON-RPC에서 접수한 요청을 MCP에서 재전송하는 경우, 영수증 만료 시점도 검증했다. [435 입력과 접근성](435_GPUI_윈도우_입력과_접근성.md) · [437 개정 복구](437_Rust_개정_이력과_저장_복구.md) · [438 공개 요청과 만료](438_네이티브_공개요청과_MCP.md) · [남은 작업 순서](../09_개발계획/07_현행버전_완료후_리팩토링.md#지금-이어갈-작업)
