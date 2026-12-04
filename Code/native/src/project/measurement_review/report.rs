//! @brief 비교에 사용한 모든 표본, 조건과 계산 영수증을 한 봉인 보고서에 모은다.

use super::*;
use crate::protocol::measurement_comparison_query;

const COMPARISON_FIELDS: &[&str] = &["left","right","right_port_order","row","column","frequency_policy"];
const COMPARISON_LIMIT: usize = 1024 * 1024;

impl Project
{
    /// @brief 공개 비교 계산을 재사용하고 당시 고정한 원본과 결과를 함께 보존한다.
    pub(super) fn prepare_comparison_report(&self, input: &Value, id: Uuid, revision: Uuid) -> Result<MeasurementOutput>
    {
        let parameters = &input["parameters"];
        let comparison = &parameters["comparison"];
        if comparison.as_object().is_none_or(|fields| fields.len() != COMPARISON_FIELDS.len()
            || COMPARISON_FIELDS.iter().any(|key| !fields.contains_key(*key)))
        {
            return Err(Error::Schema("고정 비교 보고서의 입력 필드가 다릅니다."));
        }

        let mut sample_query = comparison.clone();
        sample_query["offset"] = json!(0);
        sample_query["limit"] = json!(201);
        let mut first = self.compare_measurements(&sample_query, measurement_comparison_query("measurement.compare", &sample_query)?)?;
        let mut points = take_items(&mut first["points"])?;
        let mut executions = vec![first["engine"]["execution"].clone()];
        let mut offset = first["next_offset"].as_u64();
        while let Some(next) = offset
        {
            sample_query["offset"] = json!(next);
            let query = measurement_comparison_query("measurement.compare", &sample_query)?;
            let mut page = self.compare_measurements(&sample_query, query)?;
            points.extend(take_items(&mut page["points"])?);
            executions.push(page["engine"]["execution"].take());
            offset = page["next_offset"].as_u64();
        }

        let mut condition_query = json!({"left":comparison["left"],"right":comparison["right"],"offset":0,"limit":32});
        let mut conditions = Vec::new();
        offset = Some(0);
        while let Some(next) = offset
        {
            condition_query["offset"] = json!(next);
            let query = measurement_comparison_query("measurement.conditions", &condition_query)?;
            let mut page = self.compare_measurements(&condition_query, query)?;
            conditions.extend(take_items(&mut page["items"])?);
            offset = page["next_offset"].as_u64();
        }
        if first["total"].as_u64() != Some(points.len() as u64) || first["condition_count"].as_u64() != Some(conditions.len() as u64)
        {
            return Err(Error::Integrity("비교 보고서의 전체 표본 또는 조건 수가 다릅니다."));
        }

        let path = self.api_path()?;
        let (engine, manifest_uri, manifest) = measurement_engine(&path)?;
        let context = first["measurement_context"].clone();
        let preview = json!({"total":points.len(),
            "comparable_points":points.iter().filter(|point| !point["difference_ri"].is_null()).count(),
            "points":&points[..points.len().min(32)]});
        first["points"] = Value::Array(points);
        first["next_offset"] = Value::Null;
        first["condition_differences"] = Value::Array(conditions);
        first["condition_next_offset"] = Value::Null;
        let stored = json!({"schema":"rfad.measurement-comparison-record/0.1","id":id,"name":parameters["name"],
            "draft_time_utc":input["draft_time_utc"],"input":parameters,"source_revision":revision,
            "comparison":first,"executions":executions,"host_source":engine["host_source"],"physics_validated":false});
        let raw = canonical_bytes(&stored)?;
        if raw.len() > COMPARISON_LIMIT
        {
            return Err(Error::Resource("고정 비교 보고서가 1 MiB를 초과했습니다."));
        }

        let uri = format!("{path}/measurement/{id}/comparison.json");
        let artifact = reference(&uri, &raw);
        let entry = json!({"id":id,"name":parameters["name"],"artifact":artifact});
        let output = json!({"dataset_id":null,"record":null,"record_artifact":artifact,"descriptor":null,"page":null,
            "summary":{"name":parameters["name"],"physics_validated":false},"context_assessment":context,
            "comparison_preview":preview,"issues":[],"engine":{"executions":executions,"host_source":engine["host_source"]},
            "changes":[{"field":"measurement.comparison","label":"고정 비교 보고서","before":null,"after":parameters["name"]}]});
        let files = BTreeMap::from([(uri,raw),(manifest_uri,manifest)]);
        Ok(MeasurementOutput {entry,output,network:None,files})
    }
}

fn take_items(value: &mut Value) -> Result<Vec<Value>>
{
    match value.take()
    {
        Value::Array(items) => Ok(items),
        _ => Err(Error::Integrity("고정 비교의 표본 또는 조건 목록이 다릅니다.")),
    }
}
