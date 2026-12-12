//! @brief 같은 봉인 설계에서 발행한 RF 판정의 등록 참조와 선택한 인계 사본을 대조한다.

use super::*;

/// @brief 저장한 프로젝트 상대 경로에만 소유 경로를 붙여 공개 조회의 봉인 참조와 대조한다.
fn same_snapshot(original: &Value, snapshot: &Value, owner: &str) -> bool
{
    if original == snapshot
    {
        return true;
    }
    let Some(uri) = original["artifact"]["uri"].as_str().filter(|uri| uri.starts_with("snapshots/")) else
    {
        return false;
    };
    let mut qualified = original.clone();
    qualified["artifact"]["uri"] = json!(format!("{owner}/{uri}"));
    qualified == *snapshot
}

/// @brief 검증을 다시 실행하지 않고 명시 스냅샷에 속하는 각 판정의 최초 등록값을 열거한다.
pub(super) fn append(project: &Project, snapshot: &Value, revision: Uuid, rows: &mut Vec<Evidence>) -> Result<()>
{
    for (id, campaign) in &project.state.rf_validations
    {
        if campaign.snapshot["snapshot_id"] != snapshot["snapshot_id"]
        {
            continue;
        }
        let owner = project.api_path()?;
        if *id != campaign.id || !same_snapshot(&campaign.snapshot, snapshot, &owner)
        {
            return Err(Error::Integrity("RF 판정의 캠페인 또는 봉인 설계가 등록 원본과 다릅니다."));
        }
        for report in &campaign.reports
        {
            let report_id = original_id(&report["report_id"])?;
            let uri = format!("{owner}/rf-validations/{id}/reports/{report_id}.json");
            let artifact = &report["artifact"];
            if artifact["uri"] != uri || !artifact["sha256"].as_str().is_some_and(crate::archive::valid_digest)
                || artifact["bytes"].as_u64().is_none_or(|bytes| bytes == 0)
                || !report["assessment_hash"].as_str().is_some_and(crate::archive::valid_digest)
                || !report["created_at"].is_i64() || !report["status"].is_string()
            {
                return Err(Error::Integrity("인계할 RF 판정의 소유 경로, 해시 또는 등록 정보가 다릅니다."));
            }
            let name = format!("{} / {report_id}", campaign.name);
            let detail = json!({
                "validation_id": id,
                "assessment_hash": report["assessment_hash"],
                "created_at": report["created_at"]
            });
            rows.push(Evidence::row(Kind::VerificationReport, report_id, revision, json!(name),
                report["status"].clone(), artifact.clone(), detail));
        }
    }
    Ok(())
}

/// @brief 복사에 동의한 RF 판정마다 ZIP 안의 경로에 결합할 원래 기록이다.
pub(super) struct Binding
{
    report_id: Uuid,
    status: Value,
    detail: Value,
}

impl Binding
{
    /// @brief 등록 참조 조회와 사본 발행을 분리해 미선택 원문을 읽지 않는다.
    pub(super) fn from_row(item: &Evidence) -> Self
    {
        Self { report_id: item.id, status: item.status.clone(), detail: item.detail.clone() }
    }

    /// @brief 파일 SHA-256을 통과한 같은 바이트에서 판정의 정규 해시와 발행 주체를 대조한다.
    pub(super) fn verify(&self, owner: &str, snapshot: &Value, raw: &[u8]) -> Result<()>
    {
        let report: Value = serde_json::from_slice(raw)
            .map_err(|_| Error::Integrity("인계할 RF 판정 원문이 JSON 형식과 다릅니다."))?;
        if report["profile"] != RF_VALIDATION_PROFILE
            || !same_snapshot(&report["snapshot"], snapshot, owner)
            || report["report_id"] != json!(self.report_id) || report["status"] != self.status
            || report["validation_id"] != self.detail["validation_id"]
            || report["created_at"] != self.detail["created_at"]
            || canonical_bytes(&report)? != raw || self.detail["assessment_hash"] != canonical_hash(&report)?
        {
            return Err(Error::Integrity("선택한 RF 판정의 캠페인, 스냅샷 또는 원래 판정 정보가 다릅니다."));
        }
        Ok(())
    }
}

/// @brief 정규 해시까지 바꾼 다른 캠페인·판정·스냅샷을 원래 선택의 사본으로 받아들이지 않는다.
#[cfg(test)]
#[test]
fn rf_handoff_rejects_mismatched_report_ownership() -> Result<()>
{
    let owner = "projects/독립 사본";
    let id = Uuid::new_v4();
    let campaign = Uuid::new_v4();
    let snapshot = json!({"snapshot_id": Uuid::new_v4(), "content_hash": "a".repeat(64)});
    let source = json!({
        "profile": RF_VALIDATION_PROFILE, "snapshot": snapshot, "report_id": id,
        "status": "partial_evidence", "validation_id": campaign, "created_at": 123
    });
    let mut binding = Binding
    {
        report_id: id,
        status: source["status"].clone(),
        detail: json!({"validation_id": campaign, "created_at": 123, "assessment_hash": canonical_hash(&source)?}),
    };
    let raw = canonical_bytes(&source)?;
    binding.verify(owner, &snapshot, &raw)?;
    binding.detail["assessment_hash"] = json!(sha256(&raw));
    assert!(matches!(binding.verify(owner, &snapshot, &raw), Err(Error::Integrity(_))));
    for field in ["validation_id", "report_id", "snapshot"]
    {
        let mut other = source.clone();
        if field == "snapshot"
        {
            other[field]["snapshot_id"] = json!(Uuid::new_v4());
        }
        else
        {
            other[field] = json!(Uuid::new_v4());
        }
        binding.detail["assessment_hash"] = json!(canonical_hash(&other)?);
        let changed = canonical_bytes(&other)?;
        assert!(matches!(binding.verify(owner, &snapshot, &changed), Err(Error::Integrity(_))));
    }
    Ok(())
}
