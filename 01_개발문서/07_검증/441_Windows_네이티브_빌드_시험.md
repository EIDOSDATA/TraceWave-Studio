# Windows 네이티브 Preview 빌드와 시험

2026-12-04 KST에 Windows 11 Pro x64 빌드 26300에서 Rust 1.100.0 MSVC, Windows SDK, clang-cl 23.1.7과 CMake 4.4.3을 사용했다. 빌드와 시험의 PATH를 Cargo, 컴파일러, CMake, Ninja, Git과 Windows 시스템 경로로 구성했다. Python 명령 세 종류를 찾을 수 없는 상태에서 OCCT 런타임 폴더만 시험 시 추가했다.

새 빌드 폴더에서 OCCT C++ 작업자를 Release로 두 번역 단위부터 빌드했다. Rust 프로젝트 코어와 GPUI도 빈 Cargo 산출물 폴더에서 빌드했다. Rust 일반 시험, GPUI의 UTF-16 조합 및 겹친 면 선택 시험, OCCT의 외부 STEP 공유 조립 재수신, 공식 openEMS의 명시 입력 및 저장 PCB 2포트 시험이 모두 통과했다. 기존 의존성 캐시에서 `-Offline -Verify`로 같은 조합을 별도로 실행했다. [빌드 진입점](../../Code/native/build-windows.ps1)

LLVM의 PE 가져오기 표 검사로 빌드한 실행 파일과 공급 라이브러리의 전이 의존성을 Windows 시스템 라이브러리 경계까지 추적했다. Rust 코어 한 개, GPUI 한 개, OCCT 작업자 포함 37개, openEMS 실행 파일 포함 52개에서 Python DLL 참조는 0건이었다. 실제 네이티브 작업 실행 검수는 [OCCT](439_네이티브_OCCT_작업자_첫_검수.md)와 [openEMS](440_네이티브_openEMS_두포트_검증.md)에 있다.

## 내부 검수 ZIP 설치와 재설치

동일한 실행 파일 및 공급 라이브러리에서 설치 ZIP을 두 번 만들었다. 파일 매니페스트 항목은 95개였고 두 ZIP의 SHA-256은 `ae9c42996d68d3d390204b6d424673c77c9e6c4d340363257fef1184e7dfb73f`로 일치했다. 실제 크기는 52,809,643바이트였다. C++ 작업자와 openEMS의 DLL은 각 실행 파일 옆에 두었고 내부 ZIP에 사용한 OCCT·openEMS·CSXCAD 원본 고지를 포함했다. [OCCT 배포](https://github.com/Open-Cascade-SAS/OCCT/releases/tag/V7_9_3) [openEMS 고지](https://github.com/thliebig/openEMS/blob/v0.37.0/COPYING) [CSXCAD 고지](https://github.com/thliebig/CSXCAD/blob/v0.7.0/COPYING)

PATH에 Windows 시스템 폴더만 넣은 상태에서 한글 경로에 설치했다. 패키지의 실행 파일로 프로젝트를 열고 CAD와 두 포트 해석을 실행했다. 설치된 GPUI의 본창과 분리 창에서 UI Automation 이름·역할·값 변경과 초점 복귀를 확인했다. 설치 폴더 제거 후 재설치하고 해석의 31개 주파수를 다시 읽었으며 외부 프로젝트 두 폴더에서 파일 42개의 경로와 SHA-256이 일치했다. 이번 설치 시험의 입력은 UI Automation으로 실행했다.

ZIP에서 고지 파일 하나를 바꾸면 최종 설치 경로를 게시하기 전에 해시 오류가 반환됐다. 설치 후 파일을 바꾸면 제거 전 검사에서 거절됐고 실행 파일을 보존했다. 기존 바이트를 돌려놓고 Windows PowerShell 5.1에서 제거했을 때 설치 폴더에 사용자가 만든 메모는 유지됐다.

제2 Windows 환경에서의 VC++ 전제 조건, 깨끗한 설치와 재설치, 서명 및 배포 고지 목록은 정식 설치 후보에서 검수한다. 등록된 WSL2 Ubuntu 24.04와 26.04는 `ext4.vhdx` 경로에서 `ERROR_PATH_NOT_FOUND`를 반환했다. Linux X11/Wayland는 실행 가능한 Linux 환경과 실제 그래픽 세션이, macOS Metal은 사용 가능한 Mac이 필요하다. [Windows VC++ 런타임 안내](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)
## NF2FF를 포함한 Windows 검수판

내부 ZIP `TraceWave-Studio-Native-NF2FF.zip`의 SHA-256은 `226e38ffffb0bc0b4db6f9a18aef3802d0626e70a022803044b3ca6e1c05b156`이다. 파일 91개 중 PE 89개의 전이 가져오기에서 Python DLL 참조는 0건이었다. 공식 `nf2ff.exe`와 `nf2ff.dll`을 함께 넣었으며 실행 파일 SHA-256은 `93fe893797d64892a153be3dbbe2db90cad3c03954b9af77cac3dd942328032c`이다.

현재 Windows 호스트의 한글 경로에 설치한 Rust 코어와 공식 native 엔진으로 2포트 방사 해석을 완료했다. Windows 시스템 경로만 둔 PATH에서 실행했고 결과의 원거리장 HDF5 두 파일을 재열었다. 별도 검수의 실제 NF2FF 자식을 취소하고 기존 프로젝트 원본 결과를 검증했다. [방사 계산 검증](440_네이티브_openEMS_두포트_검증.md)
