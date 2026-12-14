//! @brief 기준 설계와 연구 등록을 확인하고 접수 당시 응답을 마지막 연구 상태와 구분한다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json};
use crate::archive::valid_digest;
use crate::canonical_hash;
use crate::project::study::StudyStatus;

mod evidence;
mod receipts;
#[cfg(test)]
mod tests;

/// @brief 연구 식별자를 입력 문자열과 같은 정규 UUID로 확인한다.
pub(super) fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Integrity("연구 접수의 식별자가 올바르지 않습니다."))
}

/// @brief 등록과 응답 중 한쪽만 보존된 경우에도 미등록으로 판단하지 않는다.
pub(super) fn registered(state: &State, id: Uuid) -> bool
{
    let target = json!(id);
    state.studies.contains_key(&id) || state.design_sweeps.contains_key(&id)
        || state.studies.values().any(|study| study.id == id)
        || state.study_receipts.values().any(|entry| entry.response["study_id"] == target)
}

/// @brief 등록 직후의 기준과 이후 실행 상태를 같은 상태 파일에서 읽는다.
pub(super) fn report(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, key: Option<Uuid>) -> Result<Value>
{
    if state.studies.iter().any(|(index, study)| study.id == id && *index != id)
    {
        return Err(Error::Integrity("같은 연구 ID가 다른 색인에 등록됐습니다."));
    }
    let (kind, entry, status) = match (state.studies.get(&id), state.design_sweeps.get(&id))
    {
        (Some(study), None) if study.id == id =>
        {
            let entry = serde_json::to_value(study)?;
            let kind = if entry["specification"]["field_adaptive"].is_object()
            {
                "adaptive"
            }
            else
            {
                "grid"
            };
            (kind, entry, study.state)
        }
        (None, Some(sweep)) =>
        {
            let entry = serde_json::to_value(sweep)?;
            let status = serde_json::from_value(entry["run"]["status"].clone())?;
            ("sweep", entry, status)
        }
        _ => return Err(Error::Integrity("연구 ID에 해당하는 등록을 하나로 확인할 수 없습니다.")),
    };
    let definition = evidence::verify(path, header, state, id, kind, &entry)?;
    let (action, response, controls) = receipts::verify(state, id, key, kind, status, &definition)?;
    let snapshot = &entry["snapshot"];
    Ok(json!({
        "kind":"study", "id":id, "input":snapshot["revision_id"], "study_type":kind, "name":entry["name"],
        "action":action, "response_state":response, "state":status, "active":status.active(), "controls":controls,
        "snapshot":snapshot["snapshot_id"], "canonical":snapshot["content_hash"], "definition_sha":entry["definition"]["sha256"],
        "review_hash":definition["review_hash"], "baseline_reused":definition["specification"]["field_adaptive"]["baseline_reused"],
    }))
}
