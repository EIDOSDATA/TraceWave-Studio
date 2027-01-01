//! @brief 설계 편집기와 이탈 확인에서 파일 저장 및 화면 갱신 실패를 같은 기준으로 안내한다.

use tracewave_core::Error;

/// @brief 저장 자체가 실패한 경우와 저장한 뒤 화면을 다시 읽지 못한 경우를 구분한다.
pub(in crate::workspace) fn save_advice(error: &Error, saved: bool) -> Option<&'static str>
{
    if saved
    {
        return Some("개정은 저장됐습니다. 프로젝트 파일을 읽을 수 있는지 확인하고 다시 시도하세요.");
    }
    let Error::Io(cause) = error else
    {
        return None;
    };
    if cause.kind() == std::io::ErrorKind::PermissionDenied
        || cfg!(windows) && matches!(cause.raw_os_error(), Some(32 | 33))
    {
        Some("저장 실패 · 파일 사용 여부와 폴더 쓰기 권한을 확인한 뒤 다시 저장하세요.")
    }
    else
    {
        Some("개정을 저장하지 못했습니다. 저장 위치와 남은 공간을 확인한 뒤 다시 저장하세요.")
    }
}

/// @brief 파일 교체 거절과 저장 후 갱신 오류에서 안내가 뒤바뀌지 않는다.
#[test]
fn blocked_save_and_refresh_have_separate_guidance()
{
    let error = Error::Io(std::io::ErrorKind::PermissionDenied.into());
    let advice = save_advice(&error, false).unwrap();
    for hint in ["저장 실패", "파일 사용 여부", "쓰기 권한", "다시 저장"]
    {
        assert!(advice.contains(hint));
    }
    assert!(save_advice(&error, true).unwrap().contains("개정은 저장"));
    assert!(save_advice(&Error::Conflict("다른 개정"), false).is_none());
}
