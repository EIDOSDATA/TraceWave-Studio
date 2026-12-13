# TraceWave Studio 개발 영역

TraceWave Studio의 네이티브 개발판은 Rust + GPUI 본체, C++ OCCT 작업자와 네이티브 openEMS/CSXCAD를 사용한다. [네이티브 기술 구성](../01_개발문서/03_아키텍처/01_소프트웨어_아키텍처.md#gpui-stack) [네이티브 수용 기준](../01_개발문서/07_검증/01_검증과_수용_기준.md#native-acceptance)

**화면을 설계하거나 GPUI를 수정할 때는 [GUI 설계와 평가 기준](../01_개발문서/04_화면설계/29_GUI_설계와_평가_기준.md)부터 읽는다.** 대표 작업과 보존할 값, 변경 전후를 비교할 시험을 먼저 정한다.

## Windows 네이티브 Preview 빌드

Windows x64 개발 셸에서 저장소 루트를 열고 Rust 1.100.0 MSVC 도구 체인, CMake, Ninja와 OCCT 7.9.3을 준비한다. `$buildRoot`는 산출물 폴더, `$occtCmake`는 OCCT의 `OpenCASCADEConfig.cmake` 폴더, `$runtimeDlls`는 OCCT와 공급 배포본의 실행 DLL 폴더 배열, `$openEms`는 네이티브 openEMS 0.37.0 실행 파일 경로다.

```powershell
.\Code\native\build-windows.ps1 -BuildRoot $buildRoot -OcctCmakeDirectory $occtCmake `
    -OcctRuntimeDirectories $runtimeDlls -OpenEmsExecutable $openEms -Verify
```

기본 빌드에서 Rust 코어와 GPUI는 각각 `core/debug`, `gpui/debug`에 있고 OCCT Release 작업자는 `cad`에 있다. `-Verify`는 코어·GPUI 시험, 독립 STEP을 쓰는 OCCT 조립 시험과 해석기 경로를 제공했을 때 두 실제 openEMS 시험을 실행한다. `-Offline`은 Cargo 및 CMake의 의존성이 채워진 빌드 환경에서 사용한다. Windows SDK와 clang-cl을 별도 배치한 환경에서는 `-CMakeToolchainFile`로 링크 및 리소스 컴파일러를 지정할 수 있다. [클린 빌드 및 바이너리 검사](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md)

내부 검수 ZIP을 만들 때는 `llvm-readobj`로 PE 의존성을 읽는다. `$notices`에는 OCCT 라이선스와 예외 문서를 포함해 이름이 서로 다른 공급자 고지 파일의 경로를 배열로 지정한다. `$package`와 `$setup`은 새 ZIP과 EXE의 전체 경로다. 기본 Debug 빌드의 예는 다음과 같다.

```powershell
$core = Join-Path $buildRoot 'core/debug/tracewave-core.exe'
$studio = Join-Path $buildRoot 'gpui/debug/tracewave-studio-preview.exe'
$cad = Join-Path $buildRoot 'cad/tracewave-cad-worker.exe'
.\Code\native\package-windows.ps1 -Core $core -Studio $studio -CadWorker $cad `
    -CadRuntimeDirectories $runtimeDlls -OpenEms $openEms -NoticeFiles $notices -OutputZip $package
.\Code\native\build-windows-setup.ps1 -Package $package -OutputSetup $setup
& $setup -VerifyPackage -NoPause
if ($LASTEXITCODE -ne 0)
{
    throw '내장 패키지 검증에 실패했습니다.'
}
$installRoot = Join-Path $env:LOCALAPPDATA 'TraceWave Studio Native'
& $setup -InstallPath $installRoot -NoPause
```

Setup은 Windows .NET Framework x64의 C# 컴파일러로 만들며 네이티브 ZIP과 설치 스크립트, ZIP의 SHA-256을 내장한다. `-VerifyPackage`로 설치 전에 내장 파일을 검사한다. 설치 경로에는 아직 존재하지 않는 전용 폴더를 지정한다. [설치본 실행과 제거](#실행) · [시안 84 이후 같은 PC에서 재설치한 결과](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#시안-84-이후-windows-setup-재검수)

## 제조사 카탈로그 생성

저장소 루트에서 빌드한 `$core`로 공개 자료 묶음을 SQLite로 생성한다. 생성할 DB는 원문 자료 폴더 밖에 둔다.

```powershell
$catalogPath = 'Code/.local/pcb-catalog/catalog.sqlite'
& $core catalog $catalogPath build '00_참고자료/PCB RF ANT/05_PCB_Dielectric_Data_2026'
& $core catalog $catalogPath status
$env:TRACEWAVE_CATALOG = (Resolve-Path -LiteralPath $catalogPath).Path
```

기존 카탈로그를 의도적으로 교체할 때는 `build`의 원문 경로 뒤에 `--replace`를 붙인다. GPUI와 공개 서비스는 같은 경로를 읽는다. [카탈로그 생성과 조회](../01_개발문서/05_기능설계/03_재료/01_기판카탈로그_조회계약.md#오프라인-구축과-실행)

## 독립 RF 기준 계산

빌드한 `$core`에 입력 JSON을 전달한다.

```powershell
& $core rf-reference halfwave-pattern $thetaInput
& $core rf-reference dipole-assessment $patternInput
& $core rf-reference symmetric-sheet $sheetInput
```

`halfwave-pattern`에는 각도 배열 `theta_deg`를 넣는다. `dipole-assessment`에는 `theta_deg`, 각도별 `normalized_power` 행렬과 `directivity_linear`·`radiation_efficiency`를 담은 `metrics`를 넣는다. `symmetric-sheet`에는 `frequency_hz`, `conductivity_s_per_m`, `thickness_m`, `permeability_h_per_m`를 양수로 명시한다. 계산값과 적용 가정은 JSON으로 출력한다. [RF 기준과 RC10 수치 대조](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#독립-rf-기준식의-rust-이식)

고정 PEC 다이폴의 준비 입력을 확인할 때는 `pec-dipole-preparation`을 사용한다. 입력에 정규 `project_id`, `case` 값 `pec-dipole-nf2ff`, `grid_mm` 값 3, 2.5 또는 2를 넣는다. 격자와 정규화 규약, openEMS와 nf2ff의 XML을 JSON으로 반환한다. [세 격자의 준비 대조](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#고정-pec-다이폴의-네이티브-준비)

별도 빈 프로젝트의 스냅샷에서 공개 `solver.plan`의 `analysis_profile`을 `rfad.openems.reference-benchmark/0.1`로 지정한다. `settings`에는 같은 `case`와 `grid_mm`를 넣고 `solver.prepare`, `job.submit` 순으로 실행한다. 준비와 계산을 완료한 작업의 참조를 다음 작업에 전달한다. `postprocess_only`는 같은 준비 계획의 완료 결과를 지정하면 봉인한 파형과 NF2FF 결과로 새 후처리 자료를 만든다. [실제 작업의 네이티브 검증](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#고정-pec-다이폴의-실행과-재후처리)

한 격자를 준비하고 실제 계산·독립 재후처리와 재열기를 확인하려면 아래 명령을 사용한다. `-GridMm`는 3, 2.5, 2 중 하나다. `-PrepareOnly`를 붙이면 준비와 재열기만 진행한다.

```powershell
pwsh -NoProfile -File Code/native/verify-nf2ff-reference.ps1 `
    -Core 'path/to/tracewave-core.exe' -OpenEms 'path/to/openEMS.exe' `
    -Workspace 'path/to/new-rf-workspace' -GridMm 3 -Report 'path/to/new-report.json'
```

## 공개 RF 검증 캠페인

공개 JSON-RPC와 MCP에서 `rf.validation.preview`로 빈 프로젝트의 예상 개정과 이름을 검토한다. 같은 이름·개정과 `review_hash`를 `rf.validation.create`에 전달한다. 각 `dipole-1`부터 `dipole-3`까지 `plan`과 `prepare`를 완료한 뒤 `solve`와 `postprocess`를 명시적으로 접수한다. `rf.validation.assess`가 별도 불변 판정을 발행하며, `rf.validation.get`에 보고서 ID를 주면 openEMS를 연결하지 않은 세션에서도 읽을 수 있다. [공개 입력과 예산](../01_개발문서/05_기능설계/04_해석결과/08_독립참조와_유한검증_계약.md#4-공개-rpc와-화면-조회-흐름) · [실제 실행과 재열기](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#공개-rf-검증-캠페인)

저장소 루트에서 공개 요청을 재현한다. `-PrepareOnly`를 붙이면 세 격자 준비와 첫 보고서의 재열기까지 확인한다.

```powershell
pwsh -NoProfile -File Code/native/verify-rf-campaign.ps1 `
    -Core 'path/to/tracewave-core.exe' -OpenEms 'path/to/openEMS.exe' `
    -Workspace 'path/to/new-rf-workspace' -Report 'path/to/new-report.json'
```

새 작업 영역으로 시작한다. 재개할 때는 같은 작업 영역과 보고서의 `project_id`, `validation_id`를 `-ProjectId`, `-ValidationId`로 지정한다. 이전 단계는 완료 상태일 때 건너뛰고, 진행 중이거나 종료에 실패한 단계는 오류로 반환한다. `-Report`에는 매번 새 파일을 지정한다.

고정 PEC 다이폴은 세 격자에서 실행했다. 평면 도체와 유한 급전은 각각 세 건의 계획 요청을 `E_UNSUPPORTED`로 거절한다. [물리 입력과 측정 자료의 재개 조건](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#6단계-rf-사례의-실행-조건-재확인)

## 표현식과 UUID 그래프 비교

공개 `r1-rc10` 비교 환경에서 만든 표현식 기준 JSON을 현행 코어의 `expression-check`로 검증한다. 기준 생성은 공개 RC10의 `Code/tools/check_expression_portability.py --generate`를 사용한다.

```powershell
& $core expression-check 'path/to/rc10-expression-baseline.json' 'path/to/new-expression-report.json'
```

공개 기준의 소스 지문과 본문 해시를 먼저 확인한다. 계산값과 IEEE 754 표현이 다르면 위치를 기록하고 종료 코드를 실패로 반환한다. 새 보고서 파일만 생성한다. [Windows 비교 결과](../01_개발문서/07_검증/438_네이티브_공개요청과_MCP.md#표현식과-uuid-의존성의-정확-비교)

## 문헌 카드 원문 검증

저장소 루트에서 아래 명령으로 내장 카드의 G031 중첩 ZIP과 Gerber 원문 행, G001·G008·G009의 PDF 식별자를 확인한다.

```powershell
pwsh -NoProfile -File Code/native/verify-template-sources.ps1
pwsh -NoProfile -File Code/native/verify-template-sources.ps1 -Printed
pwsh -NoProfile -File Code/native/test-template-sources.ps1
```

## 시스템 구성

| 구성 | 저장소 경로 |
| --- | --- |
| 편집·저장·개정·공개 서비스 | Rust 코어 `Code/native` |
| Windows·Linux 화면 | GPUI `Code/native/gpui` |
| STEP과 메시 생성 | 직접 OCCT를 호출하는 C++ 작업자 `Code/native/cad` |
| 전자기 해석 | Rust 입력·후처리와 네이티브 openEMS/CSXCAD |
| RC10 비교 | [고정 RC10 설치·소스와 독립 비교](native/comparison/README.md) |

<a id="python-이식-대상"></a>

### Python 비교 환경 분리

제품·빌드·시험·설치 경로의 Python 이식을 마쳤다. `Code/native/comparison`의 스크립트는 공개 RC10의 독립 사본에서만 사용한다. 이전 wxWidgets·SDL3 및 Python 서비스와 검증 도구는 이식 직전 개정에 보존했다. [비교 원문과 해시](native/comparison/README.md) · [제품 트리 검증](../01_개발문서/07_검증/441_Windows_네이티브_빌드_시험.md#제품-트리의-rc10-격리)

## 실행

네이티브 Preview는 설치 폴더의 `bin`에서 실행한다. `$installRoot`는 설치 때 지정한 경로다. `-InstallPath`를 생략했다면 기본값은 `%LOCALAPPDATA%\TraceWave Studio Native`다.

```powershell
$preview = Join-Path $installRoot 'bin/tracewave-studio-preview.exe'
& $preview
```

프로젝트를 열기 전에 작업자 경로와 연결 상태를 확인하려면 `& $preview --environment`, 사용자 설정만 열려면 `& $preview --preferences`를 실행한다. 개발 빌드에서는 `$preview` 대신 빌드한 `$studio`를 사용한다. [환경 진단과 설정](../01_개발문서/07_검증/436_GPUI_저장개정_기판과_S11.md#ui23environment-실제-작업자-연결과-오류-복구)

제거할 때는 창을 닫고 같은 Setup으로 `& $setup -InstallPath $installRoot -Remove -NoPause`를 실행한다. 설치 목록에 있는 파일은 해시를 확인한 뒤 제거한다. 등록되지 않은 파일이 남은 폴더는 보존하므로 재설치 전 경로를 확인한다. [설치 및 제거 스크립트](native/install-windows.ps1)

## 시험과 기록

빌드 시험은 [Windows 빌드](#windows-네이티브-preview-빌드)의 `-Verify`로 실행한다. 문서와 문헌 출처는 아래 명령으로 검사한다.

```powershell
pwsh -NoProfile -File Code/native/check-documents.ps1
pwsh -NoProfile -File Code/native/test-template-sources.ps1
```

공개 RC10과 비교할 때는 고정 설치 원문의 보존 ZIP을 써서 독립 사본에서 같은 명령을 실행한다. [공개 API와 MCP](../01_개발문서/07_검증/438_네이티브_공개요청과_MCP.md) · [개정과 복구](../01_개발문서/07_검증/437_Rust_개정_이력과_저장_복구.md)
