//! @brief Windows에서 CAD 프로젝트를 직접 열 때 주 스레드의 스택 여유를 확보한다.

/// @brief 실행 파일의 가상 주소 예약량만 조정하고 초기 할당량과 라이브러리 설정은 유지한다.
fn main()
{
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo::rustc-link-arg-bin=tracewave-studio-preview=/STACK:8388608");
    }
}
