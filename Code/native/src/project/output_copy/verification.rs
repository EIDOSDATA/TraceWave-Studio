//! @brief 제조 ZIP의 발행 기록·매니페스트·실제 파일에서 같은 형식 검수 결과를 확인한다.

use crate::{Error, Result};
use serde_json::Value;

/// @brief 검수 당시의 보고서 전체를 대조하고 형식 검수로 제조·물리·외부 수신의 합격을 주장하지 않는다.
pub(super) fn check(item: &Value) -> Result<()>
{
    let report = &item["report"];
    if report != &item["result"]["verification"] || report != &item["manifest"]["verification"]
        || report["schema"] != "rfad.exchange-verification/0.1" || report["profile"] != item["profile"]
        || report["status"] != "passed_profile" || report["kernel_independent"] != false
        || report["manufacturing_verified"] != false || report["physics_verified"] != false
        || report["recipient_application_verified"] != false
    {
        return Err(Error::Integrity("제조 사본의 등록 검수 결과·매니페스트·원래 보고서 또는 검증 범위가 다릅니다."));
    }
    Ok(())
}
