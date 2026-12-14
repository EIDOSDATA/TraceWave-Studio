//! @brief 등록 시의 RF 검증 계획, 설계 사본과 판정별 보존 원문을 대조한다.

use super::*;
use crate::canonical_bytes;
use crate::project::RF_VALIDATION_PROFILE;

/// @brief 등록 소유 경로에서 읽은 정규 바이트만 판정과 계획으로 사용한다.
fn read(root: &Path, uri: &str, reference: &Value) -> Result<Value>
{
    if reference["uri"] != uri
    {
        return Err(Error::Integrity("RF 검증 원문의 보존 경로가 등록 ID와 다릅니다."));
    }
    let raw = original::read_file(root, uri, reference, 256 * 1024)?;
    let value = crate::protocol::unique_json(&raw).map_err(|_| Error::Integrity("RF 검증 원문을 읽을 수 없습니다."))?;
    if canonical_bytes(&value)? != raw
    {
        return Err(Error::Integrity("RF 검증 원문의 정규 바이트가 다릅니다."));
    }
    Ok(value)
}

/// @brief 최초 검토 때 없던 등록 ID·스냅샷·검토 해시만 제외하고 과거 계획 자체로 해시를 복원한다.
fn check_plan(entry: &Value, plan: &Value, project: Uuid) -> Result<()>
{
    let snapshot = &entry["snapshot"];
    let mut reviewed = plan.clone();
    let object = reviewed.as_object_mut().ok_or(Error::Integrity("RF 검증 계획이 객체가 아닙니다."))?;
    for field in ["validation_id", "snapshot", "review_hash"]
    {
        object.remove(field);
    }
    if plan["schema"] != RF_VALIDATION_PROFILE || plan["validation_id"] != entry["id"] || plan["name"] != entry["name"]
        || plan["project_id"] != json!(project) || plan["revision_id"] != snapshot["revision_id"]
        || plan["project_hash"] != snapshot["content_hash"] || plan["snapshot"] != *snapshot
        || snapshot["sealed_at"] != entry["created_at"] || snapshot["description"] != entry["name"]
        || plan["review_hash"] != canonical_hash(&reviewed)? || !plan["criteria"]["dipole"].is_object()
    {
        return Err(Error::Integrity("RF 검증 계획의 소유자, 고정 설계 또는 검토 해시가 다릅니다."));
    }
    Ok(())
}

/// @brief 판정 시점별 기준을 확인하고 미확립한 축은 원래 상태명으로 반환한다.
fn assessment(root: &Path, folder: &str, entry: &Value, plan: &Value, report: &Value, id: Uuid) -> Result<(Value, Value)>
{
    let view = read(root, &format!("{folder}/reports/{id}.json"), &report["artifact"])?;
    let states = &view["validation_states"];
    if view["profile"] != RF_VALIDATION_PROFILE || view["report_id"] != json!(id) || view["validation_id"] != entry["id"]
        || view["created_at"] != report["created_at"] || !view["created_at"].is_i64()
        || view["status"] != report["status"] || view["status"] != "partial_evidence" || view["physics_validated"] != false
        || view["plan_hash"] != entry["definition"]["sha256"] || report["assessment_hash"] != canonical_hash(&view)?
        || ["name", "snapshot", "criteria", "runtime_identity", "assessment_engine"].iter().any(|field| view[*field] != plan[*field])
        || !states["independent_reference"]["state"].is_string() || !states["mesh"]["state"].is_string()
        || states["measurement"]["state"] != "unknown" || states["manufacturing"]["state"] != "unknown"
    {
        return Err(Error::Integrity("RF 판정의 소유 캠페인, 기준 또는 판정 원문이 등록과 다릅니다."));
    }
    let summary = json!({
        "report_id":id, "created_at":view["created_at"], "status":view["status"], "assessment_hash":report["assessment_hash"],
        "independent_reference":states["independent_reference"]["state"], "mesh":states["mesh"]["state"],
        "measurement":states["measurement"]["state"],
    });
    Ok((summary, view))
}

/// @brief 결과의 실행 범위는 판정 보고서 게시 여부와 독립적으로 등록 계획과 스냅샷에서 확인한다.
pub(super) fn definition(root: &Path, header: &DesktopProjectHeader, state: &State, entry: &Value) -> Result<(Value, String)>
{
    let id = original::identity(&entry["id"])?;
    let reference = &entry["definition"];
    let uri = reference["uri"].as_str().unwrap_or_default();
    crate::archive::validate_path(uri).map_err(|_| Error::Integrity("RF 검증 정의의 경로가 올바르지 않습니다."))?;
    let prefix = format!("projects/{}", uri.split('/').nth(1).unwrap_or_default());
    let folder = format!("{prefix}/rf-validations/{id}");
    let plan = read(root, &format!("{folder}/definition.json"), reference)?;
    check_plan(entry, &plan, header.project_id)?;
    original::snapshot(root, header, state, &entry["snapshot"], &prefix)?;
    Ok((plan, folder))
}

/// @brief 프로젝트 사본의 현재 이름과 별도로 원래 소유 폴더와 모든 판정의 고유 ID를 확인한다.
pub(super) fn verify(path: &Path, header: &DesktopProjectHeader, state: &State, entry: &Value) -> Result<(Value, Vec<Value>)>
{
    let root = path.canonicalize()?;
    let (plan, folder) = definition(&root, header, state, entry)?;
    let mut ids = BTreeSet::new();
    let mut reports = Vec::new();
    let mut known_jobs = BTreeSet::new();
    for report in entry["reports"].as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Integrity("RF 판정 목록 또는 보고서 수가 올바르지 않습니다."))?
    {
        let report_id = original::identity(&report["report_id"])?;
        if !ids.insert(report_id)
        {
            return Err(Error::Integrity("같은 RF 판정이 중복 등록됐습니다."));
        }
        let (summary, view) = assessment(&root, &folder, entry, &plan, report, report_id)?;
        known_jobs = phases::reported_jobs(state, entry, &plan, &view, &known_jobs)?;
        reports.push(summary);
    }
    Ok((plan, reports))
}
