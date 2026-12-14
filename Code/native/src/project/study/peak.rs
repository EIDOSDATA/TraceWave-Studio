//! @brief 수렴 보고서가 지목한 한 주파수에서 인접 두 수준의 직접 복소 S11을 확인한다.

use super::{Project, Study, assessment::distance};
use crate::canonical::canonical_hash;
use crate::project::network_page::NetworkPage;
use crate::{Error, Result};
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 행 위치와 사례 순번을 혼동하지 않고 게시된 두 수준과 최대 위치를 읽는다.
fn peak(pair: &Value, adaptive: bool, levels: usize) -> Result<([usize; 2], f64, f64)>
{
    let index = |value: &Value| value.as_u64().and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n < levels).ok_or(Error::Integrity("저장된 수준 번호가 연구 범위를 벗어났습니다."));
    let left = index(&pair["left"])?;
    let right = index(&pair["right"])?;
    if left + 1 != right
    {
        return Err(Error::Integrity("보고서의 두 수준이 인접하지 않습니다."));
    }
    let (hz, maximum) = if adaptive
    {
        (&pair["worst_frequency_hz"], &pair["max_s11_complex_delta"])
    }
    else
    {
        let metrics = &pair["port"]["metrics"];
        (&metrics["worst_s11_frequency_hz"], &metrics["max_s11_complex_delta"])
    };
    let recorded = |value: &Value| value.as_f64().filter(|n| n.is_finite() && *n >= 0.)
        .ok_or(Error::MissingArtifact("최대 차이나 해당 주파수가 기록되지 않았습니다."));
    Ok(([left, right], recorded(hz)?, recorded(maximum)?))
}

/// @brief 정확히 일치하는 유효 표본만 읽는다. 결측값을 영이나 인접 값으로 대체하지 않는다.
fn sample(marker: &Value, hz: f64) -> Result<[f64; 2]>
{
    let point = &marker["point"];
    if marker["found"] != true || point["frequency_hz"].as_f64() != Some(hz)
    {
        return Err(Error::MissingArtifact("해당 주파수가 실행 원문에 없습니다."));
    }
    if point["valid"] != true || !point["index"].is_u64() || point["origin"] != "computed"
    {
        return Err(Error::MissingArtifact("해당 주파수의 유효한 직접 계산 S11 표본이 없습니다."));
    }
    let value = |key: &str| point[key].as_f64().filter(|n| n.is_finite())
        .ok_or(Error::Integrity("복소 S11의 실수 또는 허수가 유효하지 않습니다."));
    Ok([value("real")?, value("imag")?])
}

impl Project
{
    /// @brief 고정한 판정과 두 원문을 다시 검증한다. 수렴 여부나 최대 위치를 새로 판정하지 않는다.
    /// @param id 보고서의 연구 식별자.
    /// @param artifact 화면에서 확인한 판정 파일의 봉인 정보.
    /// @param index 게시된 비교 목록에서 선택한 행 번호.
    /// @return 양쪽 실행과 표본, 자료 지문 및 선택 주파수의 복소 차이 크기.
    pub fn desktop_study_peak(&self, id: Uuid, artifact: &Value, index: usize) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::MissingArtifact("선택한 연구가 없습니다."))?;
        if study.assessment.as_ref() != Some(artifact)
        {
            return Err(Error::Conflict("연구 판정이 없거나 보고서를 연 뒤 변경되었습니다."));
        }
        self.verify_study_definition(study)?;
        let saved = self.read_study_assessment(study)?.ok_or(Error::MissingArtifact("게시한 연구 판정이 없습니다."))?;
        let pair = saved["comparisons"].get(index).ok_or(Error::MissingArtifact("선택한 수준 쌍이 없습니다."))?;
        let adaptive = study.specification["field_adaptive"].is_object();
        let ([left, right], hz, maximum) = peak(pair, adaptive, study.cases.len())?;
        if adaptive
        {
            if study.cases[right].sample_evidence.as_ref() != Some(pair)
            {
                return Err(Error::Integrity("전계 연구의 저장된 표본 비교가 다릅니다."));
            }
            self.adaptive_sample_comparison(study, right)?;
        }
        let (a, first) = self.peak_sample(study, left, hz)?;
        let (b, second) = self.peak_sample(study, right, hz)?;
        let delta = distance(a, b)?;
        if (delta - maximum).abs() > 8. * f64::EPSILON * delta.max(maximum)
        {
            return Err(Error::Integrity("두 원문에서 읽은 차이와 보고서의 저장값이 일치하지 않습니다."));
        }
        Ok(json!({"frequency_hz":hz, "samples":[first,second], "delta":delta}))
    }

    /// @brief 입력 스냅샷과 준비 계획에 속한 완료 실행에서만 첫 포트의 반사 계수를 읽는다.
    fn peak_sample(&self, study: &Study, level: usize, hz: f64) -> Result<([f64; 2], Value)>
    {
        let case = &study.cases[level];
        let (_, data) = self.verified_study_case_data(study, case)?;
        let data = data.ok_or(Error::MissingArtifact("선택한 수준에 완료된 실행이 없습니다."))?;
        let table = NetworkPage::decode(&data)?;
        if !table.is_s()
        {
            return Err(Error::Integrity("선택한 실행에 산란 계수 원문이 없습니다."));
        }
        let marker = table.marker([0, 0], hz)?;
        let values = sample(&marker, hz)?;
        Ok((values, json!({"level":level, "run":case.result_id, "sha256":canonical_hash(&data)?,
            "index":marker["point"]["index"], "real":values[0], "imag":values[1]})))
    }
}
