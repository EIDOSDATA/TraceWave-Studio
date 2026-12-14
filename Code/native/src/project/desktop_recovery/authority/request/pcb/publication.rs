//! @brief PCB 전송과 별도로 저장된 읽기 작업·보고서와 적용 명령의 소유 관계를 대조한다.

use super::*;
use crate::jobs::Operation;
use crate::project::{NativeCommand, pcb_import::PCB_IMPORT_PROFILE};

/// @brief 원문을 모두 받았더라도 실제 읽기 작업이 등록되고 봉인된 경우에만 분석 상태를 표시한다.
pub(super) fn verify(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, upload: &Value,
    report: &mut Value) -> Result<()>
{
    let mut jobs = state.jobs.values().filter(|job| matches!(&job.operation,
        Operation::PcbImportParse {upload_id, ..} if *upload_id == id));
    let sealed = upload["status"] == "sealed";
    if let Some(job) = jobs.next()
    {
        if !sealed || jobs.next().is_some() || upload["parse_job_id"] != json!(job.id) || job.revision.is_none()
            || job.request_digest != digest(header.project_id, "pcb.import.parse", &json!({"upload_id":id}))?
        {
            return Err(Error::Integrity("PCB 전송과 원문 읽기 작업의 접수 정보가 다릅니다."));
        }
        let record = records::job(path, header, state, job.id)?;
        report["input"] = record["input"].clone();
        report["parse_state"] = record["state"].clone();
        if record["state"] == "completed"
        {
            verify_result(path, id, upload, job)?;
        }
    }
    else if sealed || !upload["parse_job_id"].is_null()
    {
        return Err(Error::Integrity("봉인한 PCB 원문의 읽기 작업이 없습니다."));
    }
    verify_application(path, header, state, id, report)
}

/// @brief 읽기 완료 응답의 파일 목록과 보고서 해시를 확인하고 제조·물리 판정을 추정하지 않는다.
fn verify_result(path: &Path, id: Uuid, upload: &Value, job: &crate::jobs::Job) -> Result<()>
{
    let Operation::PcbImportParse {runtime, ..} = &job.operation else
    {
        return Err(Error::Integrity("PCB 읽기 작업의 종류가 다릅니다."));
    };
    let result = &job.events.last().ok_or(Error::Integrity("PCB 읽기 응답이 없습니다."))?["operation_result"];
    if result["profile"] != PCB_IMPORT_PROFILE || result["status"] != "parsed_unapplied"
        || result["upload_id"] != json!(id) || result["format"] != upload["format"]
        || result["source_files"] != upload["source_files"] || result["runtime"] != *runtime
    {
        return Err(Error::Integrity("PCB 읽기 응답과 봉인한 원문이 다릅니다."));
    }
    let root = path.canonicalize()?;
    let uri = format!("{}/parsed/{}.json", evidence::prefix(&root, id)?, job.run_id);
    let raw = evidence::read(&root, &uri, &result["report"], 768 * 1024)?;
    let parsed = crate::protocol::unique_json(&raw).map_err(|_| Error::Integrity("PCB 읽기 보고서가 올바르지 않습니다."))?;
    if parsed["schema"] != "rfad.pcb-parse/0.1" || parsed["format"] != upload["format"]
        || parsed["raw_preservation_required"] != true || parsed["manufacturing_verified"] != false
        || parsed["physics_verified"] != false || crate::canonical_bytes(&parsed)? != raw
    {
        return Err(Error::Integrity("PCB 읽기 보고서와 접수한 원문 형식이 다릅니다."));
    }
    let sources = upload["source_files"].as_array().ok_or(Error::Integrity("봉인된 PCB 파일이 없습니다."))?;
    let entries = parsed["records"].as_array().filter(|rows| rows.len() == sources.len())
        .ok_or(Error::Integrity("PCB 보고서와 봉인한 파일 수가 다릅니다."))?;
    if sources.iter().any(|source| !entries.iter().any(|entry| entry["path"] == source["path"]))
        || parsed["losses"].as_array().is_none_or(|rows| json!(rows.len()) != result["loss_count"])
    {
        return Err(Error::Integrity("PCB 읽기 결과와 원문 파일 또는 손실 기록 수가 다릅니다."));
    }
    Ok(())
}

/// @brief 현재 개정이 바뀌어도 최초 적용의 부모, 정규 개정 해시와 공개 요청 해시를 사용한다.
fn verify_application(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, report: &Value) -> Result<()>
{
    let mut found = false;
    for entry in state.receipts.values()
    {
        let Some(NativeCommand::PcbImport {upload_id, review_hash, mapping, acknowledged_losses, reason}) = &entry.native_command else
        {
            continue;
        };
        if *upload_id != id
        {
            continue;
        }
        let receipt = &entry.receipt;
        let revision = receipt.new_revision;
        if found || report["parse_state"] != "completed" || report["applied_revision"] != json!(revision)
            || receipt.project_id != header.project_id || state.quarantined_revisions.contains(&revision)
            || !crate::archive::valid_digest(review_hash) || entry.public.is_none()
        {
            return Err(Error::Integrity("PCB 원문 적용과 명령의 접수 개정이 다릅니다."));
        }
        let document = header.read_document(path, revision)?;
        let parents = document["parent_revision_ids"].as_array().filter(|parents| parents.len() == 1)
            .ok_or(Error::Integrity("PCB 적용 명령의 기준 개정을 확인할 수 없습니다."))?;
        let parent = identity(&parents[0])?;
        if parent == revision || state.quarantined_revisions.contains(&parent) || canonical_hash(&document)? != receipt.revision_hash
        {
            return Err(Error::Integrity("PCB 적용 개정의 부모 또는 정규 해시가 다릅니다."));
        }
        header.read_document(path, parent)?;
        let input = json!({"upload_id":id, "expected_revision":parent, "command_id":entry.command_id,
            "mapping":mapping, "acknowledged_losses":acknowledged_losses, "reason":reason, "review_hash":review_hash});
        if digest(header.project_id, "pcb.import.apply", &input)? != entry.request_hash
        {
            return Err(Error::Integrity("PCB 적용 명령의 원래 요청 해시가 다릅니다."));
        }
        found = true;
    }
    if !found && !report["applied_revision"].is_null()
    {
        return Err(Error::Integrity("PCB 원문의 적용 개정에 해당하는 명령이 없습니다."));
    }
    Ok(())
}
