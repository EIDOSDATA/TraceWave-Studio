# 네이티브 OCCT 작업자 첫 검수

2026-12-04 KST에 Windows 11 Pro x64 빌드 26300에서 실행했다. OCCT 7.9.3 Windows x64 배포 ZIP을 사용했고 파일 SHA-256은 `afbef3457fbc4a2bdca0608e0fe284392f51e4c2c42ccbfb9df7168d8e4eb9b3`였다. CMake 4.4.3, clang-cl 23.1.7, Rust 1.100.0 MSVC와 LLD로 빌드했다. CAD 작업자 실행과 네이티브 대조 시험의 PATH에서 Python을 제외했다. [공식 OCCT 배포](https://github.com/Open-Cascade-SAS/OCCT/releases/tag/V7_9_3)

- Rust 코어가 저장 개정에서 기판·적층·도체의 mm 투영을 만들고 C++ 작업자 프로세스를 실행했다. 작업자는 OCCT 호출로 유전체와 라운드 끝단 선·원호 도체를 만들고 STEP AP242, B-rep, 표시 메시와 재수신 검증 결과를 기록했다.
- 공개 RC10 CAD 시험의 저장 개정 `8d4e444c-c086-46a2-bc88-c07afffbdcd1`에서 동일한 몸체 ID 3개와 삼각형 692개를 얻었다. 재수신한 유전체 부피는 2400 mm³, 두 선형 도체는 각각 약 0.164372233930 mm³였다. 바운딩 박스의 최대 오차는 약 `6.94e-18 mm`, 최대 부피 오차는 약 `3.89e-16 mm³`였다.
- +90°와 −90° 원호의 STEP 재수신은 각각 고체 한 개였다. 두 부피를 반지름 4 mm의 원호 길이, 도체 폭 0.5 mm, 양단 반원과 두께 0.035 mm로 산출한 `0.116827976805 mm³`와 대조했다.
- Rust는 스냅샷, 원본 매핑, 표시 메시, 작업자 바이너리와 산출물의 해시를 검증하고 게시 매니페스트를 만들었다. 실패하는 프로세스에 재요청했을 때 이전 매니페스트가 그대로 읽혔고 게시 폴더는 늘어나지 않았다. STEP 재수신은 같은 OCCT 커널의 검사다.

Windows SDK와 C++ 도구 체인을 준비한 뒤 공식 OCCT의 `cmake` 경로를 `$occtCmake`에 지정한다. OCCT와 함께 공급된 실행 DLL 디렉터리를 PATH에 포함한다.

```powershell
cmake -S Code/native/cad -B Code/build/native-cad -DOpenCASCADE_DIR=$occtCmake
cmake --build Code/build/native-cad --config Release
cargo run --locked --manifest-path Code/native/Cargo.toml -- cad $project $worker
```

`TRACEWAVE_CAD_WORKER`와 `TRACEWAVE_RC10_CAD_EVIDENCE`를 지정해 `cargo test --locked --manifest-path Code/native/Cargo.toml native_occt_roundtrip -- --ignored --nocapture`로 대조를 재현한다. RC10 원본의 준비 방법은 [게시 메시 대조](436_GPUI_저장개정_기판과_S11.md)에 있다.

## 관통 도금 비아와 패드

같은 장비에서 외부 두 도체층과 유전체, 원형·사각 패드, 관통 비아를 지정한 별도 프로젝트를 만들었다. 완성 홀 0.6 mm, 도금 0.05 mm, 공구 지름 0.7 mm와 적층 두께 1.07 mm로 절삭과 중공 도금을 생성했다. 도금 고체의 부피는 독립 중공 원통 산술과 같은 `0.109248884529 mm³`였다. STEP AP242 재수신 후 비아와 두 패드 사이의 B-rep 최소 거리는 각각 0 mm였고, 기판을 절삭한 몸체에도 비아 원본 ID가 남았다. 공구 지름을 0.9 mm로 바꾼 사본은 작업자가 거절했다.

## 외부 STEP 부품의 중첩 공유 조립체

한글 상대 경로의 STEP 부품 한 개를 Rust 코어가 해시와 함께 복사한 뒤 OCCT XDE 작업자에 전달했다. C++ 작업자는 동일한 부품 정의를 두 인스턴스에서 참조하는 하위 조립체를 상위 조립체에 배치하고 AP242로 저장했다. STEP의 배치 관계에 기록한 이름을 재수신 후 인스턴스에 다시 결합했다. [OCCT 7.9.3 STEP 이름 읽기 소스](https://github.com/Open-Cascade-SAS/OCCT/blob/V7_9_3/src/STEPCAFControl/STEPCAFControl_Reader.cxx#L1408-L1487)

- 실제 재수신 결과는 한글 경로 `상위 조립/브래킷/오른쪽` 및 `상위 조립/브래킷/왼쪽`, 각각 (20, 8, 2) mm 및 (0, 8, 2) mm였다. 각 인스턴스는 고체 한 개, 부피 약 0.164372233930 mm³였고 두 인스턴스가 같은 XDE 부품 정의를 가리켰다.
- 요청 원본과 외부 부품의 바이트가 게시 사본에 그대로 남았다. 프로젝트 ID, 저장 개정, 원본 해시, 작업자 해시와 검증 파일의 해시를 게시했다. 폴더 밖 부품 참조와 잘못된 최상위 정의 요청은 오류를 반환했고 이전 게시 파일이 유지됐다.
- 공개 RC10 CAD 대조, 관통 비아, 중첩 조립을 포함해 `cargo test --locked --manifest-path Code/native/Cargo.toml native_occt -- --ignored --nocapture`의 실제 작업자 시험 세 건이 통과했다. Rust CLI의 조립 호출은 `cargo run --locked --manifest-path Code/native/Cargo.toml -- assemble $project $worker $request`를 사용한다.

## 저장 원본의 내부 관통 절삭

별도의 Windows 프로젝트에 원형 지름 4 mm, 45° 캡슐의 전체 길이 6 mm 및 폭 2 mm, 직각 삼각형 바닥 5 mm 및 높이 4 mm를 저장했다. Rust가 원본 치수와 절삭 ID를 작업자 입력으로 전달했고 OCCT가 60 × 40 × 1 mm 유전체에서 세 공구를 차집합했다. STEP AP242 재수신의 유전체는 하나의 고체였다. 부피는 독립 산술 `2400 − (4π + 8 + π + 10)`과 같은 `2366.292036732051 mm³`였다. 재열기한 표시 메시에는 세 절삭의 원본 UUID가 포함됐고 사용자 치수와 출처를 담은 프로젝트 개정은 그대로 읽혔다.

기판 바깥으로 나간 공구, 도체와 겹치는 공구, 다른 절삭과 겹치는 공구는 각각 게시 전에 거절했다. 같은 Windows/OCCT 환경에서 기존 사례와 새 절삭을 포함한 네이티브 작업자 시험 네 건이 통과했다.

## 공개 OCCT 작업과 자식 종료

공개 RC10의 고정 CAD 설계에서 도체를 복제한 별도 Windows 시험 프로젝트를 만들었다. `snapshot.create`로 개정을 봉인하고 `geometry.build`로 실제 OCCT 작업자를 실행했다. STEP 헤더에서 AP242 스키마를 읽었고 몸체와 고체가 각각 49개였다. `cad.latest`에서 완료한 실행과 봉인 산출물을 읽었다.

두 번째 실행에서 실제 OCCT PID를 읽은 뒤 다른 프로젝트를 열었다. `job.cancel`은 `cancel_requested`를 반환했고, 프로세스 핸들의 종료를 확인한 뒤 `cancelled`와 회수 시간을 게시했다. 세 번째 실행에서는 서비스 프로세스 자체를 강제 종료했고 Windows Job Object가 소유 OCCT 자식도 종료하는 것을 확인했다. 다시 접속하면 그 작업의 상태는 `interrupted`였다.

취소 및 서비스 종료 뒤 이전에 게시한 파일의 바이트와 게시 개수가 유지됐다. 새 키로 재실행이 완료됐고 새 MCP 프로세스에서 이전 취소 키의 최초 영수증이 반환됐다. `TRACEWAVE_CAD_WORKER`와 `TRACEWAVE_RC10_CAD_EVIDENCE`를 지정해 `cargo test --locked --manifest-path Code/native/Cargo.toml --test public_process native_cad_public_cancel_reaps_process_and_keeps_previous_result -- --ignored --nocapture`로 재현한다.

새 Windows 설치 ZIP의 SHA-256은 `0ebf0598274d126ade8f6f0d7265d8ff7db742ba9ba4e6ae852369e5fee127fc`였다. 설치 경로의 CLI가 별도 환경 변수 없이 같은 설치의 OCCT 작업자를 찾았다. Python과 외부 OCCT DLL 경로가 없는 PATH에서 공개 취소 PID 11608을 6.9961 ms에 회수했고, 서비스 강제 종료 시 두 번째 PID 8432가 종료됐다.

## 공개 STEP 포함 검토와 발행

공개 RC10과 Rust의 독립 사본에 같은 개정과 스냅샷 `ca316fc6-c695-46e5-8bd2-1e74ffb7bbea`를 고정했다. 공개 `export.preview`의 TaskRef로 층 두 개, 포함 도체 하나, 출력 제외 도체 `00000000-0000-0000-0000-000000000007`과 그 사유를 읽었다. Rust에서는 OCCT 실행 파일을 연결하지 않은 프로세스로 미리보기를 완료했다. 같은 프로세스에서 발행을 시도하면 `E_UNSUPPORTED`, 바뀐 스냅샷 내용 해시에는 `E_HASH`를 반환했다.

새 개정 `b226c43a-d121-417d-aeaa-6afe537bd0c2`에서 도체를 1 mm 이동해 저장한 뒤, 이전 스냅샷을 공개 `export.build`로 발행했다. Rust의 작업 `94483bfb-1c90-4787-816d-de7d31d5ad65`와 RC10의 작업 `009b22af-912c-4281-bd4f-55cd0c6ead6d`에서 각각 AP242, 몸체 두 개, 고체 두 개와 파일 여섯 개의 봉인 해시를 확인했다. Rust STEP의 SHA-256은 `a8d5a6f0614317f599423d7d5ae27b5fbc7c9f2e34a7065d55a0d83c60aefa4c`, 매니페스트는 `6ac24033ed307e1c9fb6d6c28589c378a37aa59e55f44ef70006b7c9a5351a7b`였다. 부속 파일에서 이동 전 원본과 출력 제외 도체의 사유를 읽었다.

CAD 실행 파일을 연결하지 않은 새 MCP 프로세스에서 이전 발행 키로 같은 영수증을 받았다. `cad.latest`의 STEP 결과와 `view_result`의 앞선 표시용 결과가 각각 유지됐다. 도체를 복제한 Windows OCCT 회귀 시험에서도 고체 49개, STEP 이후 표시용 결과 복원, 실행 취소와 서비스 강제 종료 뒤 이전 산출물의 바이트를 확인했다.

## 공개 STEP과 B-rep 별도 재수신

공개 `export.verify`에서 완료 작업 ID와 봉인 매니페스트 해시를 제출했다. 발행 PID 16848과 다른 OCCT reader PID 19052가 앞에서 발행한 STEP과 B-rep를 읽었다. 네이티브 검수 `c605515d-b824-4165-bedf-80aa6a32d223`와 공개 RC10 검수 `d1db9041-37c0-42e0-aaac-08f467892720`의 몸체 ID·고체 수·단면 경계·관통 구멍 수가 일치했다. 조회 원본은 이동 전 저장 개정 `8d4e444c-c086-46a2-bc88-c07afffbdcd1`이었다.

유전체 2400 mm³와 도체 0.16437223392972725 mm³를 대조했다. B-rep의 전체 부피는 2400.164372233929 mm³, 고체 두 개, 가장 큰 경계 오차는 6.94 × 10⁻¹⁸ mm였다. 검수 보고서 SHA-256은 `b49d45c7c0e1ea8f4f6b0ae2c6198ce3486c9c5ac84d66d44e19945757a86ec1`이다. 원래 파일 여섯 개와 저장 개정, 이전 `cad.latest`는 유지됐다. 새 보고서와 매니페스트를 별도 경로에 게시했고, worker 설정이 없는 새 MCP에서 같은 검수 요청의 영수증과 완료 결과를 받았다.

다른 프로젝트에서 도금 비아 `5d705ccf-16f9-4afd-b77a-347c08d533fc`를 재수신했다. 검수 `b6039e4a-7646-4106-b828-1fcd16437376`에서 고체 여섯 개, 비아의 단면 경계 두 개와 관통 구멍 한 개, 비아 부피 0.0469471752170829 mm³ 및 양쪽 패드 접촉 거리 0 mm를 확인했다. 없는 작업 ID, 잘못된 매니페스트 해시와 바이트를 바꾼 STEP은 각각 `E_NOT_FOUND`, `E_CONFLICT`, `E_HASH`였다. 검수 범위는 동일 OCCT 커널의 형상·위상 재수신이다.

## 비도금 제조 홀과 동박 관통 절삭

공개 RC10과 Rust에 같은 사본을 열어 비도금 원형 제조 홀 `58011ff1-060c-438f-8f0c-d59d7d708d4e`, 30° 회전한 비도금 슬롯 `9b05b11b-2793-46cb-95c8-fd9bd3605b86`과 내부 절삭 `e9767bd5-e09e-46ba-a652-116290854711`을 적용한 개정을 봉인했다. 원형 홀은 구리와 유전체를 관통했고 슬롯은 유전체만 절삭했다. 내부 절삭은 두 번째 동박을 두 고체로 나눴다. 원형 홀 공구 지름의 미정 상태와 슬롯의 완성 폭 1.5 mm 및 별도 공구 지름 1.6 mm는 부속 원문에 유지됐다.

네이티브 발행 `9dcf64ec-b00c-4737-aba5-4936a4dfdccf`와 공개 RC10 발행 `51f6029f-022d-41d9-9fcb-9f5e8518307c`을 각각 별도 reader에서 재검수했다. 같은 몸체 ID 세 개와 고체 네 개를 읽었다. 유전체 단면은 외곽과 구멍 세 개였고 부피는 2392.409513473074 mm³였다. 구멍 하나가 있는 동박은 0.1618982297150249 mm³, 두 고체로 나뉜 동박은 0.1513463875122296 mm³로 독립 단면 산술과 일치했다. 영향을 받은 몸체에만 해당 가공 UUID를 연결했다. 검수 `9d9ead8c-0a0d-4cb3-ae47-07d4ad0e2c74`의 보고서 SHA-256은 `3752c426ac3dcccf01b386f29a4a8587ccc9575bcc0410919ddf26c21b104168`다.

도금 상태 미정 원본은 `E_UNSUPPORTED`, 서로 겹친 공구는 `E_GEOMETRY`였고 두 경우 모두 CAD 결과를 게시하지 않았다.

## 독립 도금 제조 홀과 슬롯

기본 적층 전체의 두께 1.07 mm를 관통하는 원형 홀 `0b121ec9-5c5c-4f19-8fde-5c8eac3191a3`과 30° 회전한 슬롯 `5754a173-8504-4196-8500-50646a6cb1a5`을 공개 RC10과 네이티브 OCCT에서 각각 발행했다. 원형의 완성 지름 0.35 mm와 도금 두께 0.025 mm, 슬롯의 완성 전체 길이 1.1 mm·폭 0.4 mm와 도금 두께 0.03 mm를 사용했다. 원형의 실제 공구 지름은 미정으로 유지했고 슬롯은 공구 지름 0.46 mm를 명시했다.

네이티브 작업 `b37ddebd-f82f-4955-9f6a-a57d72dcda1e`와 RC10 작업 `fcb3299c-ff7a-4775-9d63-b5bc4bc83eee`에서 고체 아홉 개가 일치했다. 두 배럴은 각각 고체 한 개, 단면 경계 두 개와 관통 구멍 한 개였고, 부피 0.031514101306322914 mm³와 0.08830340339726434 mm³가 독립 단면 계산과 일치했다. 별도 reader에서 각 제조 홀 UUID와 양쪽 패드 ID를 읽었으며 접촉 네 곳의 거리는 모두 0 mm였다. 본래의 원형 홀과 슬롯은 PCB 원본의 독립 제조 객체로 남았다. 네이티브 검수 `f8d88d74-1acb-4e48-9609-95064fc6d9cf`의 보고서 SHA-256은 `6771e1b78aba06b46eaa326e1749e284ed96205bd4fc0117b49809442404ad4c`다.

실제 패드의 도금 여유가 부족한 경우와 양단 패드가 누락된 경우는 `E_CONNECTIVITY`, 공구 지름이 완성 폭 및 명시 도금 두께와 맞지 않는 경우는 `E_UNSUPPORTED`였다. 세 경우 모두 CAD 결과를 게시하지 않았다.

다음은 명시한 물리 표면층 가공, 저장 문서에서 얻는 외부 배치와 회전이다. 독립 커널 수용에는 동일 AP242 파일을 읽고 치수와 형상을 확인할 수 있는 별도 CAD 제품이 필요하다. [이식 계획](../09_개발계획/07_현행버전_완료후_리팩토링.md)
