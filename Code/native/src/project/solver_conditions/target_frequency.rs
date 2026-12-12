//! @brief 저장한 목표 원문과 해석 조건의 주파수 차이 및 적용 가능성을 조회한다.

use super::{Project, records, rows};
use crate::project::{design_sweep::validate_condition, design_validation::job_error, target_editor::solver_band};
use crate::{Error, Result, canonical_hash, physical_setup};
use serde_json::{Value, json};
use uuid::Uuid;

impl Project
{
    /// @brief 조회한 두 원문을 같은 저장 개정에 고정하고 설정과 작업을 변경하지 않는다.
    pub fn desktop_solver_target_comparison(&self, expected: Uuid, condition: Uuid, target: Option<Uuid>) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("목표 대역과 비교할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let source = records(&document).iter().find(|row| row["id"] == json!(condition))
            .ok_or(Error::MissingArtifact("비교할 해석 조건이 저장 개정에 없습니다."))?;
        let targets = rows(&document["targets"]);
        let options: Vec<_> = targets.iter().map(|row| json!({"id":row["id"],"name":row["name"]})).collect();
        let mut report = json!({"revision_id":expected,"condition_id":condition,
            "current":source["settings"]["frequency_hz"],"targets":options});
        if let Some(target) = target
        {
            let target = stored_target(&document, target)?;
            let proposed = candidate_band(target)?;
            report["comparison"] = compare_bands(&report["current"], &proposed);
            if let Some(diagnostic) = band_diagnostic(&source["settings"], &proposed)
            {
                report["blocking"] = diagnostic;
            }
            report["candidate"] = proposed;
            report["target"] = json!({"id":target["id"],"name":target["name"],"revision_id":target["revision_id"],
                "source_refs":target["source_refs"],"start":target["band"]["start"],"stop":target["band"]["end"]});
        }
        Ok(report)
    }
}

/// @brief 기존의 나머지 설정을 유지한 경우 적용할 수 없는 대역과 이유를 함께 반환한다.
pub(super) fn band_diagnostic(settings: &Value, proposed: &Value) -> Option<Value>
{
    let mut settings = settings.clone();
    settings["frequency_hz"] = proposed.clone();
    let error = validate_condition(&settings).err()?;
    let mut diagnostic = job_error(&error);
    if let Error::FieldContext { path, .. } = error
    {
        diagnostic["details"]["field_path"] = json!(path);
    }
    Some(diagnostic)
}

pub(super) struct TargetAdoption
{
    pub(super) frequency_hz: Value,
    pub(super) source: Value,
}

fn stored_target(document: &Value, target: Uuid) -> Result<&Value>
{
    rows(&document["targets"]).iter().find(|row| row["id"] == json!(target))
        .ok_or(Error::MissingArtifact("선택한 목표가 저장 개정에 없습니다."))
}

/// @brief 목표와 네이티브 선형 조건의 연산 순서가 다른 경우에만 목표의 정확한 표본을 제시한다.
fn candidate_band(target: &Value) -> Result<Value>
{
    let mut band = solver_band(target)?;
    if target["band"]["sampling"]["kind"] != "linear"
    {
        return Ok(band);
    }
    let Some(count) = band["count"].as_u64().filter(|n| (3..=201).contains(n)) else
    {
        return Ok(band);
    };
    let (Some(start), Some(stop)) = (band["start"].as_f64(), band["stop"].as_f64()) else
    {
        return Ok(band);
    };
    let requested = crate::project::network_page::assessment_frequencies(&target["band"])?;
    if requested != crate::project::study::linear_samples(start, stop, count as usize)
    {
        band["points"] = json!(requested);
    }
    Ok(band)
}

/// @brief 대상 원문 해시와 목표·기준 조건을 저장 명령에 고정한다.
pub(super) fn adoption(document: &Value, condition: &Value, target: Uuid) -> Result<TargetAdoption>
{
    let target = stored_target(document, target)?;
    let frequency_hz = candidate_band(target)?;
    let source = json!({"target_id":target["id"],"target_revision_id":target["revision_id"],
        "target_band_sha256":canonical_hash(&target["band"])?,"source_condition_id":condition["id"]});
    Ok(TargetAdoption { frequency_hz, source })
}

/// @brief 적용과 이력 재생에서 원문과 일치한 대역만 바뀌었는지 확인한다.
pub(super) fn verify_adoption(document: &Value, record: &Value, source: &Value) -> Result<()>
{
    let condition_id = physical_setup::identity(&source["source_condition_id"])?;
    let target_id = physical_setup::identity(&source["target_id"])?;
    let condition = records(document).iter().find(|row| row["id"] == json!(condition_id))
        .ok_or(Error::MissingArtifact("목표 채택의 기준 해석 조건이 없습니다."))?;
    let adoption = adoption(document, condition, target_id)?;
    let mut wanted = condition["settings"].clone();
    wanted["frequency_hz"] = adoption.frequency_hz;
    if *source != adoption.source
    {
        return Err(Error::Integrity("저장된 목표 출처가 원문과 다릅니다."));
    }
    if record["settings"] == wanted
    {
        return Ok(());
    }
    let target = stored_target(document, target_id)?;
    if target["band"]["sampling"]["kind"] == "linear" && wanted["frequency_hz"].get("points").is_some()
    {
        wanted["frequency_hz"] = solver_band(target)?;
        if record["settings"] == wanted
        {
            return Ok(());
        }
    }
    Err(Error::Integrity("목표에서 채택한 해석 조건이 원문과 다릅니다."))
}

pub(super) fn compare_bands(current: &Value, candidate: &Value) -> Value
{
    let existing = rows(&current["points"]);
    let proposed = rows(&candidate["points"]);
    let mut different = (0..existing.len().max(proposed.len()))
        .filter(|&index| existing.get(index).and_then(Value::as_f64) != proposed.get(index).and_then(Value::as_f64));
    let first = different.next();
    let changed_count = first.map_or(0, |_| different.count() + 1);
    json!({
        "start":current["start"].as_f64() != candidate["start"].as_f64(),
        "stop":current["stop"].as_f64() != candidate["stop"].as_f64(),
        "count":current["count"] != candidate["count"],
        "method":existing.is_empty() != proposed.is_empty(),
        "changed_points":changed_count,
        "first_point_difference":first.map(|index| json!({"position":index+1,"current":existing.get(index),"candidate":proposed.get(index)})),
    })
}
