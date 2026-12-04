# Windows 네이티브 Preview 빌드와 시험

2026-12-04 KST에 Windows 11 Pro x64 빌드 26300에서 Rust 1.100.0 MSVC, Windows SDK, clang-cl 23.1.7과 CMake 4.4.3을 사용했다. 빌드와 시험의 PATH를 Cargo, 컴파일러, CMake, Ninja, Git과 Windows 시스템 경로로 구성했다. Python 명령 세 종류를 찾을 수 없는 상태에서 OCCT 런타임 폴더만 시험 시 추가했다.

새 빌드 폴더에서 OCCT C++ 작업자를 Release로 두 번역 단위부터 빌드했다. Rust 프로젝트 코어와 GPUI도 빈 Cargo 산출물 폴더에서 빌드했다. Rust 일반 시험, GPUI의 UTF-16 조합 및 겹친 면 선택 시험, OCCT의 외부 STEP 공유 조립 재수신, 공식 openEMS의 명시 입력 및 저장 PCB 2포트 시험이 모두 통과했다. 기존 의존성 캐시에서 `-Offline -Verify`로 같은 조합을 별도로 실행했다. [빌드 진입점](../../Code/native/build-windows.ps1)

LLVM의 PE 가져오기 표 검사로 빌드한 실행 파일과 공급 라이브러리의 전이 의존성을 Windows 시스템 라이브러리 경계까지 추적했다. Rust 코어 한 개, GPUI 한 개, OCCT 작업자 포함 37개, openEMS 실행 파일 포함 52개에서 Python DLL 참조는 0건이었다. 실제 네이티브 작업 실행 검수는 [OCCT](439_네이티브_OCCT_작업자_첫_검수.md)와 [openEMS](440_네이티브_openEMS_두포트_검증.md)에 있다.

다음은 배포 파일 목록을 고정하고 VC++ 런타임, OCCT·openEMS 라이브러리와 공급 고지를 포함한 설치 후보를 만드는 작업이다. 설치, 제거, 재설치와 프로젝트 보존 해시를 대조하려면 별도의 Python 없는 Windows 환경이 필요하다.
