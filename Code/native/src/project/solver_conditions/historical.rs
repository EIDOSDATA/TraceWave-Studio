//! @brief 선택한 해석 조건과 과거 해석 결과의 봉인 입력을 비교한다.

use super::{Project, recorded_settings, records, target_frequency::{band_diagnostic, compare_bands}};
use crate::{Error, Result, archive::valid_digest, canonical_hash, physical_setup};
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
            if let Some(diagnostic) = band_diagnostic(&selected["settings"], &reusable_band(band.clone()))
            {
                report["blocking"] = diagnostic;
            }
            report["historical"] = band;
        }
        Ok(report)
    }

    /// @brief 채택 직전에 봉인 계획을 다시 확인하고 대역과 출처를 불변 명령으로 만든다.
    pub(super) fn historical_adoption(&self, condition: &Value, result: Uuid) -> Result<HistoricalAdoption>
    {
        let (reference, plan) = self.sealed_pcb_result(result)?;
        let original = &recorded_settings(&plan["case"])["frequency_hz"];
        let frequency_hz = recorded_band(original).map(reusable_band)
            .ok_or(Error::MissingArtifact("과거 해석의 원래 주파수 대역이 없습니다."))?;
        let source = json!({"artifact_id":result,"result_revision_id":plan["source_semantics"]["revision_id"],
            "analysis_plan_id":reference["plan_id"],"analysis_plan_content_hash":reference["content_hash"],
            "original_band_sha256":canonical_hash(original)?,"source_condition_id":condition["id"],"frequency_hz":frequency_hz});
        Ok(HistoricalAdoption { frequency_hz, source })
    }
}

pub(super) struct HistoricalAdoption
{
    pub(super) frequency_hz: Value,
    pub(super) source: Value,
}

/// @brief 봉인 명령을 재생할 때 대역 외 설정과 원본 식별자가 함께 유지되는지 검사한다.
pub(super) fn verify_adoption(document: &Value, record: &Value, source: &Value) -> Result<()>
{
    if !source.as_object().is_some_and(|source| source.len() == 7 && source.contains_key("frequency_hz"))
        || ["analysis_plan_content_hash", "original_band_sha256"].into_iter().any(|key| !source[key].as_str().is_some_and(valid_digest))
    {
        return Err(Error::Integrity("과거 대역 재사용의 원본 참조가 올바르지 않습니다."));
    }
    for key in ["artifact_id", "result_revision_id", "analysis_plan_id"]
    {
        physical_setup::identity(&source[key])?;
    }
    let id = physical_setup::identity(&source["source_condition_id"])?;
    let condition = records(document).iter().find(|row| row["id"] == json!(id))
        .ok_or(Error::MissingArtifact("과거 대역 재사용의 기준 조건이 없습니다."))?;
    let mut wanted = condition["settings"].clone();
    wanted["frequency_hz"] = source["frequency_hz"].clone();
    if record["settings"] != wanted
    {
        return Err(Error::Integrity("과거 대역 외의 해석 조건이 기준 원문과 다릅니다."));
    }
    Ok(())
}

fn reusable_band(mut recorded: Value) -> Value
{
    if let Some(band) = recorded.as_object_mut()
    {
        band.remove("recorded_only");
    }
    recorded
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
