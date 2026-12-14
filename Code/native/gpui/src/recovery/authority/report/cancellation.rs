//! @brief 취소 요청의 접수와 실제 종료를 구분해 작업을 다시 실행하거나 취소할 필요가 있는지 오해하지 않게 한다.

use serde_json::Value;

/// @brief 작업이 종료된 뒤의 취소 요청은 이미 기록된 종료 상태를 바꾸지 않는다.
pub(super) fn summary(receipt: &Value) -> &'static str
{
    match receipt["cancel_state"].as_str()
    {
        Some("completed") => "취소 요청 당시 이미 완료된 작업입니다. 완료 결과가 유지됩니다.",
        Some("failed" | "interrupted") => "취소 요청 당시 이미 종료된 작업입니다. 당시 상태를 확인하세요.",
        Some("cancelled") => "취소 응답 확인 · 작업이 취소 상태로 종료됐습니다.",
        _ if receipt["active"] == true => "취소 요청 확인 · 아직 종료 기록이 없습니다. 작업 상태를 다시 확인하세요.",
        _ => "취소 응답 이후 작업이 종료됐습니다. 마지막 기록에서 종료 상태를 확인하세요.",
    }
}

#[cfg(test)]
mod tests
{
    use super::summary;
    use serde_json::json;

    /// @brief 취소 요청 단계와 이미 끝난 작업의 응답을 취소 완료로 안내하지 않는다.
    #[test]
    fn cancellation_uses_response_time_and_last_known_state()
    {
        let message = |state: &str, active: bool|
        {
            summary(&json!({ "cancel_state": state, "active": active }))
        };
        assert!(message("cancel_requested", true).contains("아직 종료 기록이 없습니다"));
        assert!(message("cancel_requested", false).contains("응답 이후"));
        assert!(message("cancelled", false).contains("취소 상태로 종료"));
        assert!(message("completed", false).contains("이미 완료"));
        for state in ["failed", "interrupted"]
        {
            assert!(message(state, false).contains("이미 종료"));
        }
    }
}
