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

## 네이티브 Windows Setup 생성과 실행

- PowerShell로 Windows x64 후보 ZIP의 매니페스트, 항목 길이와 SHA-256을 스트림에서 확인한 뒤 .NET Framework의 C# 컴파일러로 ZIP·해시·설치 스크립트를 단일 실행 파일에 넣었다. Windows PowerShell 5.1의 내장 설치 명령은 지정한 경로에만 게시하고 등록된 파일을 대조한 후 제거한다. 새 파일과 기존 설치 실행 파일의 덮어쓰기를 차단했다.
- Windows 시스템 경로만 남긴 PATH에서 `python`, `python3`, `py`는 찾을 수 없었다. 93개 항목 ZIP의 SHA-256은 `225db972d02c834b6855640337a4a1050c7f8b6b0ebc29863bbaccb78b442452`, 76,925,952바이트 Setup.exe의 SHA-256은 `d2d9c52b008db46ece758cfa13bc5af24004991c49043409e7fc8825eae92e64`였다. `-VerifyPackage`로 내장한 93개 항목을 설치 전에 다시 확인했다. 별도 복사본에서 고지 바이트 변조와 Python 런타임 파일명을 거절했다.
- 한글 전용 폴더에 설치해 포함된 OCCT 작업자로 CAD를 게시했고, openEMS로 두 여기와 31개 주파수의 복소 네트워크를 생성했다. 저장 개정 `1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1`의 외부 프로젝트 32개 파일은 제거·재설치 전후 경로와 SHA-256이 일치했다. 재설치한 GPUI가 같은 저장 개정과 과거 S11을 표시했다. 네트워크 SHA-256은 `811041e47b73ce090b99a20ea0ba11362a09df955aa4dda559b47f842f60be4b`였다.
- 별도 Windows 호스트의 설치 및 서명 검증은 해당 환경에서 재개한다. 다음은 문서 링크, 승인 기준선과 시안 검증을 Python 없이 실행하는 일이다.

## 문서와 승인 시안의 Python 없는 검증

- PowerShell 7에서 현행 문서 474개의 로컬 링크 10,865개를 확인했다. 화면 전용 범위는 문서 25개와 링크 786개였다. 두 범위에서 끊어진 링크는 없었다. 전환 그림 12개의 DrawIO 연결·SVG 문자열·PNG 크기와 승인 기준선 문서 27개의 정규화 SHA-256을 대조했다. 기존 `RC10`, `Rust`, `GPUI` 표기의 파일 경로를 유지했다.
- 승인 시안 84개, 승인 UI 대응 24종, DrawIO·SVG·PNG 원본 252개의 SHA-256을 기존 보존 기록과 대조했다. DrawIO의 원래 벡터와 SVG 문자열·치수를 확인했다. Python 명령이 없는 PATH에서 독립 SVG 사본을 Edge로 렌더링했다. 84개에서 문자열 수·치수와 경계 조건이 통과했고 현재 둘러보기가 로컬 이미지 84개, 검색, 필터, 확대, 키보드 탐색과 닫기를 완료했다. 현재 브라우저가 만든 PNG 바이트는 기존 승인본과 달라 새 사본에만 남겼다.
- 새 렌더 보고서의 PNG 해시를 바꾼 시험과 승인 기록 경로로 검증 결과를 쓰는 요청을 거절했다. 두 기존 Python 검증 명령은 제품 브랜치에서 제거했고 공개 `r1-rc10` 태그의 원본 위치를 확인했다. 전체 제품 UI 수용은 실제 GPUI 단계에서 기록한다. 다음은 구현 감사와 문서 목록 생성이다.

## 문서 목록과 집계 생성의 PowerShell 전환

- Git으로 추적한 참고 자료와 실행 환경 기록, 현행 개발 문서와 편집기 안내를 읽었다. PDF는 스트림으로 SHA-256을 구하고 UTF-8 텍스트의 줄 수를 검사한다. 작업 트리 원본을 수정하지 않고 같은 바이트의 출처를 별도 경로로 끝까지 유지한다.
- Python 명령이 없는 PATH에서 한국 날짜를 2026-12-05로 고정해 별도 폴더에 목록과 집계를 생성했다. 공개 RC10 도구의 4,429개 공통 레코드에서 경로, 분류, 검토 범위, 크기, 해시와 텍스트 상태가 일치했다. 브랜치에서 추가된 SDL 비교 시제품 안내 하나를 포함해 현재 레코드는 4,430개였다. 두 도구의 동일 바이트 그룹 34개는 경로까지 일치했다.
- 기존 목록 생성 Python 진입점은 제품 브랜치에서 제거했다. 공개 `r1-rc10` 태그의 원본 위치를 확인했다. 다음은 승인 요구와 증거, 실제 공개 기능을 잇는 구현 감사다.

## 구현 감사와 현재 공개 계약 대조

- PowerShell로 승인 요구 141개, AC 404개, 검수 사례 407개, FN 46개, VT 30개와 보충 조건 12개를 다시 읽었다. 여섯 범주의 기계 레코드 1,040개가 보존 감사와 일치했다. 코드·시험·근거 파일 508개의 본문 해시를 기록했고 JSON과 기능별 Markdown을 기록한 뒤 같은 입력에서 재현했다.
- 잘못된 검수 귀속, 단계, 식별자, 허위 합격 및 문서 문자열 안의 시험 심볼을 포함한 13개 사례를 거절했다. 바꾼 JSON과 Markdown도 각각 재현 검사에서 거절했다. 보존한 기존 구현 감사와 승인 원문은 변경하지 않았다. 예전 Python 감사 도구와 해당 시험은 제품 브랜치에서 제거했고 공개 RC10 태그의 원본 위치를 확인했다.
- 승인 공개 API 30개 중 공개 RC10은 20개, 현재 네이티브 코어는 18개를 등록했다. 네이티브의 별도 확장 메서드 111개도 실제 응답으로 기록했다. 기존 `measurement.align`의 메서드 설명에 승인 식별자 `API-022`를 연결했다. 공개 RC10에 있는 `design.validate`와 `template.synthesize`의 네이티브 공개 진입점은 다음 이식 작업이다.
- Python 없는 Windows 빌드, 코어 42개, 공개 과정 3개, 저장 왕복 5개, GPUI 2개, 실제 OCCT 1개와 openEMS 2개를 통과했다. 현행 감사가 발표한 물리·제조·측정 수용 합격 수는 0개다.
