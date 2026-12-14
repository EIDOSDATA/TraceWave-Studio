//! @brief 등록해 둔 투영의 평가 지문과 목표 원문을 확인한다.

use super::{Error, Project, Result, Value, target_record};
use crate::TargetAssessmentQuery;

impl Project
{
    /// @brief 복소 자료와 연결된 평가에서만 목표를 읽는다. 현재 설계로 재평가하지 않는다.
    pub(super) fn installation_assessment(&self, anchor: &Value, pin: &Value,
        record: &Value, current: &Value) -> Result<Value>
    {
        let id = serde_json::from_value(record["id"].clone())?;
        let view = self.read_pinned_target_assessment(anchor, pin, id, TargetAssessmentQuery::Summary)?;
        if view["entry"] != *record || record["dataset_id"] != anchor["dataset_id"]
        {
            return Err(Error::Integrity("목표 평가와 원래 해석 투영의 등록 정보가 다릅니다."));
        }
        let assessment = &view["assessment"];
        let target = &assessment["evidence"]["target_original"];
        let mut row = if target.is_object()
        {
            target_record(target, current)?
        }
        else
        {
            // @brief 공개 요약에서 큰 목표가 생략된 경우 같은 봉인 파일에서 원문 전체를 다시 확인한다.
            let bytes = self.read_artifact_reference(&record["artifact"], 8 * 1024 * 1024)?;
            let full = crate::protocol::unique_json(&bytes)?;
            target_record(&full["evidence"]["target_original"], current)?
        };
        if row["id"] != record["target_id"] || row["target_revision_id"] != record["target_revision_id"]
            || row["sha256"] != assessment["target_hash"] || row["current_target_revision"] != view["current_target_revision"]
            || row["target_changed"] != view["target_changed"]
        {
            return Err(Error::Integrity("봉인한 목표의 개정 또는 원문 지문이 평가 기록과 다릅니다."));
        }
        row["target_id"] = record["target_id"].clone();
        row["id"] = record["id"].clone();
        row["dataset_id"] = record["dataset_id"].clone();
        row["assessment_name"] = record["name"].clone();
        row["assessment_sha256"] = record["artifact"]["sha256"].clone();
        row["status"] = record["status"].clone();
        Ok(row)
    }
}
