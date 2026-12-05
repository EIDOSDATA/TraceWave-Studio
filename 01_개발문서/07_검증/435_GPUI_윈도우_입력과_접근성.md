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

## 설치본과 조합 취소 회귀

2026-12-06 KST에 [새로 만든 Windows Setup](441_Windows_네이티브_빌드_시험.md#정리한-트리의-windows-설치와-재설치)의 설치본으로 검수했다. 시험 사본의 저장 개정은 `f4ba667f-9e8e-4c03-b3df-8ccf57dd1064`였다.

- 본창의 작업 메모와 분리 창의 메모에서 Windows UI Automation이 한국어 이름, `Edit` 역할, 각 AutomationId, 독립된 값과 초점을 읽었다. 키보드 Tab·Enter로 분리 창을 열고 Alt+F4로 닫았을 때 본창 입력으로 돌아왔다. 문자 자동 주입으로 `본창 한글 漢字 😀`, `분리 한글 韓 😀`를 따로 입력하고 본창 값이 유지되는 것을 확인했다.
- `앞🙂나뒤`의 `🙂나`를 역방향으로 선택한 뒤 Windows 입력 콜백과 같은 순서로 조합을 시작하고 취소했다. 수정 전에는 `앞뒤`가 남았다. 수정 후 빈 조합 갱신과 빈 조합 결과에서 모두 원래 `앞🙂나뒤`와 역방향 선택을 복원했다. 확정 경로는 `앞韓뒤`와 확정 뒤 삽입 위치를 확인했다.
- 수정한 디버그 빌드의 SHA-256은 `2f1323ed2c89fddde4e53264f5a699d30f98154ca4d223c09b669ef811c35b6e`다. GPUI 단위 시험 3개와 빌드를 통과했고, 그 실행 파일에서 두 창의 문자 자동 주입과 초점 복귀를 다시 검수했다.
- 승인 화면 **S11**의 저장 기판은 도형 4개와 `급전선 01` X 4.000→26.000 mm 선택을 표시했고, UI Automation에서 `X +1 mm 이동 후 저장` 명령을 조회했다. 승인 화면에 있는 레이어·속성 패널과 전체 도구 배치의 수용은 남아 있다.
- 승인 화면 **S30.network**의 완료한 해석 원본으로 초점을 옮겨 Enter를 눌렀다. S11 P1/P1, 표본 1–5 / 5, 2–4 GHz와 첫 2 GHz 마커를 실제 창의 UI Automation에서 읽었다. [승인 화면별 현황](433_윈도우_승인_시안_대조.md#windows-gpui-부분-검수)

현재 물리 키보드의 조합·확정·취소, 창 위치와 배율을 바꾼 뒤 한자 후보창, 내레이터 발화는 대기 중이다. 창 제어에서 한글 전환 전용 키를 전달하지 못했다. Windows 화상 키보드의 한/영 키와 두벌식 키를 사용한 시도에서도 작업 메모의 UI Automation 값은 라틴 문자 `g`에 머물렀다. 내레이터는 조작 가능한 창을 표시하지 않았다. 대화형 Windows 세션에서 실제 키보드와 내레이터 음성을 확인할 수 있을 때 두 창에서 재개한다. 승인 화면의 정식 수용은 0/84다. S11의 레이어, 선형 도체·원호·패드 속성을 검수했다. S30의 여러 고정 마커와 키보드 이동도 검수했다. 다음은 S11의 편집 도구와 S30의 마커 내보내기다. [마커 검수](436_GPUI_저장개정_기판과_S11.md#s30-네트워크-고정-마커) [레이어 검수](436_GPUI_저장개정_기판과_S11.md#s11-레이어-표시) · [도체 속성 검수](436_GPUI_저장개정_기판과_S11.md#s11-원호와-패드)
