//! @brief 선택한 해석 조건과 과거 해석 결과의 봉인 입력을 비교한다.

use super::{Project, records, target_frequency::compare_bands};
use crate::{Error, Result, physical_setup};
use serde_json::{Value, json};
use uuid::Uuid;

const PAGE: usize = 12;

impl Project
{
    /// @brief 현재 저장 조건의 입력 개정과 과거 결과의 원래 개정을 같은 단위에서 비교한다.
    pub fn desktop_solver_historical_comparison(&self, expected: Uuid, condition: Uuid, result: Uuid,
        offset: usize) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("과거 결과와 비교할 저장 개정이 바뀌었습니다."));
        }
        if offset > 100_000
        {
            return Err(Error::Schema("과거 해석 비교에서 유효한 시작 위치를 지정하세요."));
        }
        let saved = self.read_revision(expected)?;
        let selected = records(&saved).iter().find(|row| row["id"] == json!(condition))
            .ok_or(Error::MissingArtifact("비교할 해석 조건이 저장 개정에 없습니다."))?;
        let revision = physical_setup::identity(&selected["revision_id"])?;
        let input = self.state.revisions.contains_key(&revision).then(|| self.read_revision(revision)).transpose()?;
        let mut result = self.executed_condition(input.as_ref(), result, offset)?;
        let configuration = &mut result["configuration"];
        if let Some(items) = configuration["items"].as_array_mut()
        {
            items.truncate(PAGE);
        }
        let total = configuration["total"].as_u64().unwrap_or_default() as usize;
        configuration["next_offset"] = json!((offset + PAGE < total).then_some(offset + PAGE));
        let current_band = &selected["settings"]["frequency_hz"];
        let mut report = json!({"saved_revision_id":expected,"condition_revision_id":revision,
            "current":current_band,"result":result});
        if let Some(band) = recorded_band(&report["result"]["settings"]["frequency_hz"])
        {
            report["comparison"] = compare_bands(current_band, &band);
            if band["recorded_only"] == true
            {
                report["comparison"]["method"] = Value::Null;
            }
            report["historical"] = band;
        }
        Ok(report)
    }
}

/// @brief 이전 자료에 주파수 벡터만 있으면 보존한 표본을 읽고 방식은 미정으로 남긴다.
fn recorded_band(band: &Value) -> Option<Value>
{
    if band["start"].is_number() && band["stop"].is_number() && band["count"].as_u64().is_some()
    {
        return Some(band.clone());
    }
    let points = band.as_array().filter(|points| !points.is_empty() && points.iter().all(Value::is_number))?;
    Some(json!({"start":points.first()?,"stop":points.last()?,"count":points.len(),"points":points,"recorded_only":true}))
}
