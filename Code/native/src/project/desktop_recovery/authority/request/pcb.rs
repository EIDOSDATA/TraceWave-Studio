//! @brief PCB 전송 접수와 파일별 진행, 원문 읽기 작업과 실제 설계 적용을 구분한다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json, records};
use crate::canonical_hash;
use crate::project::pcb_import::{PCB_IMPORT_CHUNK_BYTES, pcb_import_capabilities};
use std::collections::BTreeMap;

mod evidence;
mod publication;
mod receipts;
#[cfg(test)]
mod tests;

/// @brief UUID의 표기와 값이 모두 동일해야 같은 전송으로 취급한다.
pub(super) fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Integrity("PCB 전송 기록의 식별자가 올바르지 않습니다."))
}

/// @brief 응답과 전송 목록 중 한쪽만 남은 경우에도 무결성 확인을 진행한다.
pub(super) fn registered(state: &State, id: Uuid) -> bool
{
    let target = json!(id);
    state.pcb_imports.contains_key(&id) || state.pcb_import_receipts.values().any(|item| item.response["upload_id"] == target)
}

/// @brief 공개 요청과 동일하게 소유 프로젝트, 명령과 실제 입력으로 해시를 계산한다.
fn digest(project: Uuid, method: &str, input: &Value) -> Result<String>
{
    canonical_hash(&json!({"method":method, "context":{"project_id":project}, "input":input}))
}

/// @brief 전송 ID는 최초 등록, 키는 당시의 단일 응답을 나타낸다. 데스크톱 직접 봉인에는 전송 응답이 없다.
pub(super) fn report(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, key: Option<Uuid>) -> Result<Value>
{
    let upload = state.pcb_imports.get(&id).ok_or(Error::Integrity("PCB 전송 영수증의 소유 원문이 없습니다."))?;
    let upload = serde_json::to_value(upload)?;
    let mut ledger = receipts::Ledger::new(state, id)?;
    let count = ledger.remaining();
    let desktop = count == 0 && upload["status"] == "sealed";
    let files = evidence::verify(path, id, &upload, &mut ledger, desktop)?;
    let mut report = json!({
        "kind":"pcb", "id":id, "format":upload["format"], "state":upload["status"],
        "receipts":count, "parse_job_id":upload["parse_job_id"], "applied_revision":upload["applied_revision"],
        "files":files, "input":null, "parse_state":null,
    });
    for field in ["bytes", "received", "chunks"]
    {
        report[field] = json!(files.iter().filter_map(|row| row[field].as_u64()).sum::<u64>());
    }
    let complete = report["received"] == report["bytes"];
    report["complete"] = json!(complete);
    if !desktop
    {
        let declarations = files.iter().map(|row| json!({
            "path":row["path"], "bytes":row["bytes"], "sha256":row["sha256"],
        })).collect::<Vec<_>>();
        ledger.check("begin", &json!({"format":upload["format"], "files":declarations}),
            json!({"upload_id":id, "status":"uploading", "chunk_bytes":PCB_IMPORT_CHUNK_BYTES}))?;
        if upload["status"] == "abandoned"
        {
            ledger.check("abandon", &json!({"upload_id":id}),
                json!({"upload_id":id, "status":"abandoned", "raw_preserved":true}))?;
        }
    }
    let (action, response) = ledger.selected(key, desktop)?;
    report["action"] = json!(action);
    report["response"] = response;
    publication::verify(path, header, state, id, &upload, &mut report)?;
    Ok(report)
}
