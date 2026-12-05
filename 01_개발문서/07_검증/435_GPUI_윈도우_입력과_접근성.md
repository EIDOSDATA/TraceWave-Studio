# Windows GPUI 본창과 분리 메모 창 입력·접근성 검수

2026-12-04 KST에 Windows 11 Pro x64 빌드 26300의 데스크톱 세션에서 실행했다. 장치는 AMD Radeon TM Graphics, 드라이버는 32.0.13074.2001이었다. Rust와 Cargo 1.100.0 MSVC, Rust 동봉 LLD, clang-cl 23.1.7과 Windows SDK 10.0.26100의 헤더·라이브러리로 디버그 빌드했다. `gpui`와 `gpui_platform`은 Zed 개정 `7030decbf6a4e3f62c78a0ef3fa30aac6d5f6fe3`을 사용하고 Cargo.lock에 고정했다. [상류 개정](https://github.com/zed-industries/zed/tree/7030decbf6a4e3f62c78a0ef3fa30aac6d5f6fe3)

관찰한 실행 파일의 SHA-256은 `9c8b1377a3c359619143db82fea46f1fc41106cb4f3917355bbf9d887114d1c2`였다. Python을 검색할 수 없는 PATH에서 Cargo 빌드와 시험, GPUI 실행을 마쳤다. PE 직접 가져오기에는 `d3d11.dll`, `dwrite.dll`, `imm32.dll`, `uiautomationcore.dll`이 있었으며 Python DLL은 0건이었다. 이 확인의 대상은 디버그 실행 파일이다.

## Windows에서 관찰한 결과

| 검수 | 조작과 관찰값 | 판정 |
| --- | --- | --- |
| 본창과 분리 창 | Rust 시험 사본을 인수로 본창을 실행했다. 분리 열기 동작으로 같은 프로세스에 다른 최상위 창이 나타났다. | 통과 |
| Windows UI Automation | 두 메모의 한국어 이름, `Edit` 역할, 안정된 AutomationId와 ValuePattern을 읽었다. SetValue로 한글·한자·이모지를 넣었고 본창과 분리 창의 값을 각각 다시 읽었다. 열기와 닫기 버튼은 `Button` 역할과 InvokePattern을 확인했다. | 통과 |
| Windows UI Automation으로 닫기와 초점 | 분리 창에서 닫기를 실행한 뒤 UIA 초점이 `main-note`로 돌아왔다. 분리 창을 다시 열었을 때 같은 세션의 메모값이 유지됐다. | 통과 |
| 키보드 경로 | 합성 Tab과 Shift+Tab으로 메모와 버튼 사이를 이동했다. 합성 Enter로 분리 창을 열고 Alt+F4로 닫아 본창 입력의 초점을 확인했다. | 합성 입력 통과 |
| Microsoft 두벌식 | 활성 창의 레이아웃은 `0x0412`였다. 두 창에서 Windows에 합성 키 `gksrmf`를 보내 UIA 값이 `한글`이 되는 것을 확인했다. Enter로 확정한 뒤 `r`을 입력하면 `한글ㄱ`이 되었고 Backspace로 조합 중인 `ㄱ`을 지우자 `한글`로 돌아왔다. 별도 합성 Escape 시도에서는 `ㄱ`이 남았다. | 조합·Enter 확정·Backspace 취소의 합성 입력 통과 |
| 조합 범위 | Rust 단위 시험에서 이모지 뒤의 UTF-16 범위에 조합을 삽입하고 갱신, 취소, 확정한 뒤 양옆 문자가 유지됐다. | 자동 시험 통과 |
| 한자 후보 위치 | 합성 한자 요청으로 후보창의 가시 영역을 확인하지 못했다. 창을 이동한 뒤의 후보 위치는 판정을 보류했다. | 실기 대기 |
| 물리 키보드와 내레이터 | 직접 키보드로 두 창을 조작한 기록과 Windows 내레이터 발화 관찰이 필요하다. | 실기 대기 |

이 빌드는 한 줄 세션 메모와 코어의 저장 개정 제목 표시를 검수하는 Preview다. 승인 시안 GPUI 실기는 **0/84**다.

## 재현과 다음 작업

Windows MSVC용 Rust 1.100.0, C++ 컴파일러, Windows SDK 및 PowerShell 7 데스크톱 세션에서 아래를 실행한다. `$exe`는 빌드한 실행 파일 경로다. `-ProjectPath`에는 [RC10 대조](434_RC10과_Rust_도체_이동_대조.md)에서 만든 독립 Rust 시험 프로젝트를 선택적으로 지정한다. `-KoreanKeyboard`를 사용하면 선택된 한국어 Microsoft IME로 합성 키 시험도 실행한다.

```powershell
cargo build --locked --manifest-path Code/native/gpui/Cargo.toml
cargo test --locked --manifest-path Code/native/gpui/Cargo.toml
& Code/native/gpui/check_windows_uia.ps1 -Executable $exe -KoreanKeyboard
```

물리 키보드와 내레이터를 사용할 수 있는 Windows 데스크톱에서 같은 빌드를 실행한다. 본창과 분리 창 각각에서 직접 입력하고, 창을 다른 위치나 배율의 화면으로 옮긴 뒤 한자 후보와 캐럿의 위치를 확인한다. UIA 도구로 확인한 이름·역할·값이 내레이터에서 어떻게 안내되는지 듣고, 창을 닫은 뒤 본창으로 돌아왔을 때의 초점과 안내를 기록한다.

저장 개정의 기판, 게시된 CAD 메시와 과거 S11을 Windows GPUI에서 연 결과는 후속 보고서에서 확인할 수 있다. [436 기판과 과거 S11](436_GPUI_저장개정_기판과_S11.md) · [남은 작업 순서](../09_개발계획/07_현행버전_완료후_리팩토링.md#지금-이어갈-작업)
