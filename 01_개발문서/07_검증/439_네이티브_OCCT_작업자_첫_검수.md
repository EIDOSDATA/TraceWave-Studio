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

기판 절삭, 도금 비아의 실제 접촉, 외부 STEP 부품과 중첩 공유 조립체, 공개 작업자의 취소·복구를 다음 CAD 단위에서 진행한다. [이식 계획](../09_개발계획/07_현행버전_완료후_리팩토링.md)
