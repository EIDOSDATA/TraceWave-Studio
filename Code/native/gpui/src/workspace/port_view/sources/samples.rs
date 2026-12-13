//! @brief 고정 결과의 분석 조건과 표본을 급전 UUID 및 개정으로 확인한다.

use super::{Error, Project, Result, Uuid, Value, rows, uuid};
use tracewave_core::PinnedResultQuery;

pub(super) struct Reading
{
    pub(super) port: Uuid,
    saved: Uuid,
    head: Uuid,
    source: Value,
    pin: Value,
    pub(super) verified: Result<Verified>,
}

pub(super) struct Verified
{
    pub(super) conditions: Value,
    pub(super) port_index: usize,
    pub(super) count: usize,
    pub(super) position: usize,
    pub(super) sample: Value,
}

impl Reading
{
    /// @brief 원본 고정 식별자, 저장·현재 개정과 급전이 같을 때만 확인한 수치를 유지한다.
    pub(super) fn matches(&self, project: &Project, port: Uuid, saved: Uuid, detail: &Value) -> bool
    {
        self.port == port && self.saved == saved && project.saved_revision() == saved && self.head == project.head()
            && self.source == detail["source"] && self.pin == detail["pin"]
    }

    /// @brief 등록 결과의 보관 개정과 당시 계산의 실제 입력 개정을 별도로 읽는다.
    pub(super) fn read(project: &Project, port: Uuid, saved: Uuid, detail: &Value) -> Self
    {
        let source = detail["source"].clone();
        let pin = detail["pin"].clone();
        let head = project.head();
        let verified = verify(project, port, saved, detail);
        Self { port, saved, head, source, pin, verified }
    }

    /// @brief 다른 프로젝트·급전·결과로 바뀐 뒤에는 예전 표본을 다시 사용하지 않는다.
    pub(super) fn move_to(&mut self, project: &Project, position: usize)
    {
        let Ok(selected) = &mut self.verified else
        {
            return;
        };
        if position >= selected.count || position == selected.position
        {
            return;
        }
        match read_sample(project, &selected.conditions, selected.port_index, position)
        {
            Ok(point) =>
            {
                selected.position = position;
                selected.sample = point;
            }
            Err(error) => self.verified = Err(error),
        }
    }
}

/// @brief 포트 순서가 서로 다르거나 같은 ID가 둘이면 임피던스를 추측하지 않는다.
pub(super) fn matching_index(detail: &Value, conditions: &Value, port: Uuid) -> Option<usize>
{
    let descriptor = &detail["descriptor"];
    if !detail["source"].is_object() || detail["source"] != conditions["source"]
        || !detail["pin"]["identity_hash"].is_string() || !detail["pin"]["dataset_sha256"].is_string()
        || detail["pin"] != conditions["pin"] || !detail["source_revision"]["id"].is_string()
        || detail["source_revision"]["id"] != conditions["lookup_revision"]
        || ["port_ids", "reference_planes", "z0_ohm", "z0_frequency_dependent", "sample_count"]
            .iter().any(|key| descriptor[*key] != conditions[*key])
    {
        return None;
    }
    let mut matches = rows(&conditions["port_ids"]).iter().enumerate()
        .filter_map(|(index, id)| (uuid(id) == Some(port)).then_some(index));
    let index = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn verify(project: &Project, port: Uuid, saved: Uuid, detail: &Value) -> Result<Verified>
{
    if project.saved_revision() != saved
    {
        return Err(Error::Conflict("저장 급전의 개정이 바뀌었습니다."));
    }
    let conditions = project.desktop_analysis_conditions(&detail["source"], &detail["pin"])?;
    let port_index = matching_index(detail, &conditions, port)
        .ok_or(Error::Integrity("선택 결과의 급전 순서, 입력 개정 또는 고정 식별자가 다릅니다."))?;
    let count = conditions["sample_count"].as_u64().filter(|count| *count > 0)
        .ok_or(Error::Integrity("확인할 결과 표본이 없습니다."))? as usize;
    let sample = read_sample(project, &conditions, port_index, 0)?;
    if sample["frequency_hz"] != detail["descriptor"]["frequency_min_hz"]
        || sample["z0_ohm"][port_index] != conditions["z0_ohm"][port_index]
    {
        return Err(Error::Integrity("첫 표본과 결과 조건의 주파수 또는 Z0가 다릅니다."));
    }
    Ok(Verified { conditions, port_index, count, position: 0, sample })
}

/// @brief S11 또는 S22에 대응하는 포트의 복소 Z0만 읽고 결측값을 이전 값으로 보간하지 않는다.
fn read_sample(project: &Project, conditions: &Value, port: usize, position: usize) -> Result<Value>
{
    let query = PinnedResultQuery::Page { channel: [port, port], offset: position, limit: 1 };
    let mut response = project.read_pinned_result(&conditions["source"], &conditions["pin"], query)?;
    let page = &response["page"];
    if response["source"] != conditions["source"] || response["pin"] != conditions["pin"]
        || page["total"] != conditions["sample_count"] || rows(&page["samples"]).len() != 1
        || page["channel"]["row"].as_u64() != Some(port as u64)
        || page["channel"]["column"].as_u64() != Some(port as u64)
        || page["samples"][0]["index"].as_u64() != Some(position as u64)
        || !page["samples"][0]["frequency_hz"].is_number()
    {
        return Err(Error::Integrity("선택한 급전 또는 주파수와 결과 표본이 다릅니다."));
    }
    Ok(response["page"]["samples"][0].take())
}

/// @brief 복소 성분 두 개가 모두 기록되어야 표본의 기준 임피던스로 표시한다.
pub(super) fn impedance(pair: &Value) -> String
{
    match (pair[0].as_f64(), pair[1].as_f64())
    {
        (Some(real), Some(0.)) => format!("{real} Ω"),
        (Some(real), Some(imaginary)) => format!("{real} {imaginary:+}j Ω"),
        _ => "미정".to_owned(),
    }
}

/// @brief 선택 위치를 넘기지 않고 양쪽 끝과 인접 기록으로만 이동한다.
pub(super) fn position(index: usize, count: usize, key: &str) -> Option<usize>
{
    if index >= count
    {
        return None;
    }
    match key
    {
        "home" => Some(0),
        "left" => Some(index.saturating_sub(1)),
        "right" => Some((index + 1).min(count - 1)),
        "end" => Some(count - 1),
        _ => None,
    }
}
