//! @brief 물리 구성 시험에서 공통으로 사용하는 고정 입력과 이력 요청이다.

mod stack;
mod surface;
mod activation;
mod part;

use super::*;
use crate::HistoryRequest;

/// @brief 두께와 시작 높이가 미정이고 기존 S11 출처가 있는 고정 입력을 읽는다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 새 명령으로 현재 개정의 실행 취소 또는 다시 실행을 요청한다.
fn history_request(expected_revision: Uuid) -> HistoryRequest
{
    HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision,
    }
}

/// @brief 물리 구성의 길이 수량에 원본과 변경 사유를 구별할 고정 출처를 남긴다.
fn fixture_length(mm: f64) -> Value
{
    json!({
        "dimension": "length",
        "display_unit": "mm",
        "status": "user_entered",
        "value_si": mm * 0.001,
        "source_refs": ["제조 원문"],
    })
}
