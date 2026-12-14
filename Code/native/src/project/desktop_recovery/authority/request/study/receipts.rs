//! @brief 연구 등록 영수증과 실행·재개·취소 요청의 원래 응답을 대조한다.

use super::*;
use crate::project::ResponseReceipt;

/// @brief 원래 요청 키의 해시가 다른 접수 종류에도 등록돼 있는지 확인한다.
fn overlaps(state: &State, key: &Uuid) -> bool
{
    state.receipts.contains_key(key) || state.jobs.contains_key(key) || state.cancellations.contains_key(key)
        || state.archive_receipts.contains_key(key) || state.selection_receipts.contains_key(key)
        || state.measurement_receipts.contains_key(key) || state.rf_validation_receipts.contains_key(key)
        || state.pcb_import_receipts.contains_key(key)
}

/// @brief 최초 입력이 남아 있는 격자 연구와 스윕은 프로젝트를 포함해 등록 해시를 재계산한다.
/// @details 적응 연구는 선택 입력 대신 물리 영역을 보존하므로 응답과 등록 해시 형식만 확인한다.
fn verify_creation(project: Uuid, kind: &str, definition: &Value, receipt: &ResponseReceipt) -> Result<()>
{
    let snapshot = &definition["snapshot"];
    let mut expected = json!({"study_id":definition["study_id"], "state":"ready", "snapshot":snapshot});
    let digest = match kind
    {
        "sweep" =>
        {
            expected["review_hash"] = definition["review_hash"].clone();
            Some(canonical_hash(&json!({"method":"sweep.create", "context":{"project_id":project}, "input":{
                "expected_revision":snapshot["revision_id"], "specification":definition["original_specification"],
                "review_hash":definition["review_hash"],
            }}))?)
        }
        "adaptive" =>
        {
            expected["baseline_reused"] = definition["specification"]["field_adaptive"]["baseline_reused"].clone();
            None
        }
        _ =>
        {
            let mut input = json!({"expected_revision":snapshot["revision_id"], "specification":definition["specification"]});
            if let Some(origin) = definition.get("desktop_input")
            {
                input["desktop_input"] = origin.clone();
            }
            Some(canonical_hash(&json!({"method":"study.create", "context":{"project_id":project}, "input":input}))?)
        }
    };
    if expected != receipt.response || digest.is_some_and(|hash| hash != receipt.digest) || !valid_digest(&receipt.digest)
    {
        return Err(Error::Integrity("연구 등록 응답 또는 요청 해시가 봉인 정의와 다릅니다."));
    }
    Ok(())
}

/// @brief 취소 요청은 이미 끝난 상태 그대로 반환할 수 있으므로 상태명만 보고 요청 동작을 정하지 않는다.
fn control(project: Uuid, id: Uuid, sweep: bool, receipt: &ResponseReceipt) -> Result<&'static str>
{
    let prefix = if sweep { "sweep" } else { "study" };
    let state = &receipt.response["state"];
    if receipt.response != json!({"study_id":id, "state":state})
    {
        return Err(Error::Integrity("연구 제어의 응답 필드가 다릅니다."));
    }
    let action = match state.as_str()
    {
        Some("running") => "start",
        Some("resuming") => "resume",
        Some("cancel_requested" | "cancelled") => "cancel",
        Some("ready" | "completed" | "interrupted" | "failed" | "blocked") if !sweep => "cancel",
        _ => return Err(Error::Integrity("연구 제어가 반환할 수 없는 접수 상태입니다.")),
    };
    let digest = canonical_hash(&json!({
        "method":format!("{prefix}.{action}"), "context":{"project_id":project}, "input":{"study_id":id},
    }))?;
    if receipt.digest != digest
    {
        return Err(Error::Integrity("연구 제어의 종류 또는 소유 프로젝트와 접수 해시가 다릅니다."));
    }
    Ok(action)
}

/// @brief 등록을 한 건으로 고정하고 요청 키를 지정했을 때만 해당 제어 응답을 선택한다.
pub(super) fn verify(state: &State, id: Uuid, key: Option<Uuid>, kind: &str, status: StudyStatus, definition: &Value)
    -> Result<(&'static str, Value, usize)>
{
    let target = json!(id);
    let mut creation = false;
    let mut controls = 0;
    let mut selected = None;
    let mut started = false;
    let mut resumed = false;
    let mut cancelled = false;
    let mut pending_cancel = false;
    for (index, receipt) in &state.study_receipts
    {
        if receipt.response["study_id"] != target
        {
            continue;
        }
        if overlaps(state, index)
        {
            return Err(Error::Integrity("연구와 다른 접수가 같은 요청 키를 사용했습니다."));
        }
        let action = if receipt.response.get("snapshot").is_some()
        {
            if creation
            {
                return Err(Error::Integrity("같은 연구 ID에 등록 영수증이 여러 건 있습니다."));
            }
            verify_creation(state.project_id, kind, definition, receipt)?;
            creation = true;
            "create"
        }
        else
        {
            let action = control(state.project_id, id, kind == "sweep", receipt)?;
            if action == "start" && started
            {
                return Err(Error::Integrity("같은 연구 ID에 최초 실행 영수증이 여러 건 있습니다."));
            }
            controls += 1;
            started |= action == "start";
            resumed |= action == "resume";
            cancelled |= receipt.response["state"] == "cancelled";
            pending_cancel |= receipt.response["state"] == "cancel_requested";
            action
        };
        if key == Some(*index) || (key.is_none() && action == "create")
        {
            selected = Some((action, receipt.response["state"].clone()));
        }
    }
    let ran = started || resumed;
    if !creation || (status == StudyStatus::Ready && (ran || cancelled || pending_cancel))
        || (status == StudyStatus::Resuming && !resumed)
        || (status == StudyStatus::CancelRequested && !pending_cancel)
        || (!ran && status != StudyStatus::Ready && !(kind == "sweep" && cancelled && status == StudyStatus::Cancelled))
    {
        return Err(Error::Integrity("연구의 등록·제어 응답과 마지막 상태를 함께 확인할 수 없습니다."));
    }
    let (action, response) = selected.ok_or(Error::Integrity("해당 연구의 요청 영수증을 찾을 수 없습니다."))?;
    Ok((action, response, controls))
}
