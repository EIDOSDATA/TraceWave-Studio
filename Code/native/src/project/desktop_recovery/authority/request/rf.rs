//! @brief 캠페인 접수 당시의 응답과 개별 실행 및 판정 이력을 같은 상태 파일에서 확인한다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json, original, records};
use crate::canonical_hash;
use std::collections::BTreeSet;

mod evidence;
mod phases;
mod receipts;
#[cfg(test)]
mod tests;

/// @brief 응답 또는 등록의 한쪽만 남은 사본도 원문 대조 대상으로 구별한다.
pub(super) fn registered(state: &State, id: Uuid) -> bool
{
    let target = json!(id);
    state.rf_validations.contains_key(&id) || state.rf_validations.values().any(|entry| entry.id == id)
        || state.rf_validation_receipts.values().any(|receipt| receipt.response["validation_id"] == target)
}

/// @brief 프로젝트 소유자와 실제 명령 및 입력으로 공개 요청 해시를 복원한다.
fn digest(project: Uuid, action: &str, input: &Value) -> Result<String>
{
    canonical_hash(&json!({"method":format!("rf.validation.{action}"), "context":{"project_id":project}, "input":input}))
}

/// @brief 실행 작업의 접수와 캠페인 제어가 서로 다른 키로 보존됐는지 검사한다.
fn overlaps(state: &State, key: &Uuid) -> bool
{
    state.receipts.contains_key(key) || state.cancellations.contains_key(key) || state.archive_receipts.contains_key(key)
        || state.selection_receipts.contains_key(key) || state.measurement_receipts.contains_key(key)
        || state.study_receipts.contains_key(key) || state.pcb_import_receipts.contains_key(key)
}

/// @brief 원문에서 읽은 등록 기준과 당시 응답을 보존하며 이후의 상태와 별도로 표시한다.
pub(super) fn report(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, key: Option<Uuid>) -> Result<Value>
{
    let campaign = state.rf_validations.get(&id).filter(|entry| entry.id == id)
        .ok_or(Error::Integrity("RF 검증 캠페인과 등록 ID가 다릅니다."))?;
    if state.rf_validations.iter().any(|(index, other)| *index != id && other.id == id)
    {
        return Err(Error::Integrity("RF 검증 캠페인이 여러 색인에 등록됐습니다."));
    }
    let entry = serde_json::to_value(campaign)?;
    let (plan, reports) = evidence::verify(path, header, state, &entry).map_err(|error| match error
    {
        Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
        {
            Error::MissingArtifact("RF 검증 정의·설계 스냅샷 또는 판정 원문이 없습니다.")
        }
        error => error,
    })?;
    let cases = plan["cases"].as_array().filter(|rows| !rows.is_empty())
        .ok_or(Error::Integrity("RF 검증 계획의 고정 사례 목록이 없습니다."))?;
    let blocked = cases.iter().filter(|row| !row["blocked_reason"].is_null()).count();
    let (jobs, active) = phases::verify(path, header, state, &entry, cases)?;
    let cancelled = entry["cancelled"] == true;
    let status = match (cancelled, active)
    {
        (true, true) => "cancel_requested",
        (true, false) => "cancelled",
        (false, true) => "running",
        (false, false) if !reports.is_empty() => "recorded",
        (false, false) => "plan",
    };
    let (action, response, controls) = receipts::verify(state, key, &entry, &plan, active)?;
    let snapshot = &campaign.snapshot;
    Ok(json!({
        "kind":"rf", "id":id, "name":campaign.name, "input":snapshot["revision_id"], "snapshot":snapshot["snapshot_id"],
        "canonical":snapshot["content_hash"], "definition_sha":entry["definition"]["sha256"], "review_hash":plan["review_hash"],
        "action":action, "response":response, "controls":controls, "state":status, "cancelled":cancelled,
        "jobs":jobs, "reports":reports, "criteria":plan["criteria"], "case_count":cases.len(), "blocked_count":blocked,
    }))
}
