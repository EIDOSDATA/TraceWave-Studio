//! @brief 편집 거절과 원본 읽기 실패를 구분하고 도면에서 이어갈 수 있는 동작을 안내한다.

use tracewave_core::Error;

/// @brief 코어가 이동을 거절한 때에만 좌표와 저장본이 그대로임을 알린다.
pub(in crate::workspace) fn move_error(error: &Error) -> String
{
    match error
    {
        Error::Unsupported("연동 편집을 수반할 수 있는 프로젝트입니다.") =>
        {
            "연동된 설계 정보가 있어 도체를 단독으로 이동하지 않았습니다. 급전 포트와 연결 관계를 확인하세요. (E_UNSUPPORTED)".to_owned()
        }
        _ => crate::core_display::error(error),
    }
}

/// @brief 이전 결과의 원문 경로가 없을 경우 다른 실행의 표본으로 대체하지 않는다.
pub(in crate::workspace) fn curve_error(error: &Error, more: bool) -> String
{
    if let Error::Io(cause) = error
    {
        if cause.kind() == std::io::ErrorKind::NotFound
        {
            let next = if more { " 다른 기록은 ‘다음 결과’에서 확인하세요." } else { "" };
            return format!("S11 원본 파일을 찾지 못했습니다. 저장 위치를 확인하세요.{next} ({error})");
        }
    }
    crate::core_display::error(error)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 저장 충돌과 단독 이동 차단을 구분하고 다른 기록이 있는 경우에만 이동 경로를 알린다.
    #[test]
    fn recovery_actions_reflect_the_failure()
    {
        let linked = Error::Unsupported("연동 편집을 수반할 수 있는 프로젝트입니다.");
        assert!(move_error(&linked).contains("단독으로 이동하지 않았습니다"));
        let conflict = Error::Conflict("개정 충돌");
        assert_eq!(move_error(&conflict), conflict.to_string());
        let missing = Error::Io(std::io::ErrorKind::NotFound.into());
        assert!(curve_error(&missing, true).contains("다음 결과"));
        assert!(!curve_error(&missing, false).contains("다음 결과"));
        assert_eq!(curve_error(&conflict, true), conflict.to_string());
    }
}
