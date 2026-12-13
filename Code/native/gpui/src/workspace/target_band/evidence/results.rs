//! @brief 완료 해석과 저장한 회로망의 서로 다른 출처를 한 건씩 확인하고 실제 S11만 읽는다.

use super::{Error, Project, Result, Uuid, Value, compare, json, rows, text, uuid};
use tracewave_core::PinnedResultQuery;

const PAGE_SIZE: usize = 5;

#[derive(Clone, Copy)]
pub(super) enum Change
{
    Source(bool),
    Entry(bool),
    Page(bool),
}

/// @brief 해석의 계산 조건과 현재 편집한 목표를 임의로 결합하지 않는다.
pub(super) struct Original
{
    pub(super) detail: Value,
    pub(super) samples: Value,
    pub(super) association: String,
}

pub(super) struct Selection
{
    pub(super) network: bool,
    pub(super) index: usize,
    pub(super) count: usize,
    pub(super) caption: String,
    pub(super) original: Result<Option<Original>>,
    catalog: Value,
}

impl Selection
{
    /// @brief 완료 해석은 시간 순서대로 조회하고 등록 회로망은 별도 목록으로 둔다.
    pub(super) fn open(project: &Project, target: Uuid, saved: Uuid) -> Self
    {
        let mut view = Self
        {
            network: false, index: 0, count: 0, caption: String::new(),
            original: Ok(None), catalog: Value::Null,
        };
        view.change(project, target, saved, Change::Source(false));
        view
    }

    /// @brief 첫 화면과 뒷면에 같은 페이지 크기와 봉인 식별자를 사용한다.
    pub(super) fn pages(&self) -> Option<(usize, usize)>
    {
        let samples = &self.original.as_ref().ok()?.as_ref()?.samples;
        let position = samples["offset"].as_u64()? as usize / PAGE_SIZE;
        let count = (samples["total"].as_u64()? as usize).div_ceil(PAGE_SIZE);
        Some((position, count))
    }

    /// @brief 유실 자료나 출처 변경 오류는 해당 항목에 남기고 이전 수치로 대체하지 않는다.
    pub(super) fn change(&mut self, project: &Project, target: Uuid, saved: Uuid, change: Change)
    {
        match change
        {
            Change::Source(network) =>
            {
                self.network = network;
                self.index = 0;
                self.count = 0;
                self.catalog = Value::Null;
            }
            Change::Entry(next) =>
            {
                if let Some(index) = step(self.index, self.count, next)
                {
                    self.index = index;
                }
                else
                {
                    return;
                }
            }
            Change::Page(next) =>
            {
                let Some((position, count)) = self.pages() else
                {
                    return;
                };
                let Some(page) = step(position, count, next) else
                {
                    return;
                };
                if let Ok(Some(original)) = &mut self.original
                {
                    match read_samples(project, &original.detail, page * PAGE_SIZE)
                    {
                        Ok(samples) => original.samples = samples,
                        Err(error) => self.original = Err(error),
                    }
                }
                return;
            }
        }
        self.caption.clear();
        self.original = self.read(project, target, saved);
    }

    /// @brief 선택한 목록의 개정과 실제로 확인한 결과의 원본을 먼저 대조한다.
    fn read(&mut self, project: &Project, target: Uuid, saved: Uuid) -> Result<Option<Original>>
    {
        let mut query = json!({"kind":"solver","offset":self.index,"limit":1,"catalog_hash":self.catalog});
        if self.network
        {
            query["kind"] = json!("network");
            query["revision_id"] = json!(saved);
        }
        let page = project.result_sources(&query)?;
        self.catalog = page["catalog_hash"].clone();
        self.count = page["total"].as_u64().unwrap_or_default() as usize;
        let Some(item) = rows(&page["items"]).first() else
        {
            return Ok(None);
        };
        self.caption = text(&item["label"]).to_owned();
        let detail = project.describe_result(&item["source"])?;
        if detail["source"] != item["source"] || detail["source_revision"]["id"] != item["source_revision_id"]
        {
            return Err(Error::Integrity("선택한 목록 항목과 결과의 입력 개정이 다릅니다."));
        }
        let samples = read_samples(project, &detail, 0)?;
        let association = if self.network
        {
            "등록한 회로망의 보존 표본입니다. 목표 변경으로 이전 판정을 다시 계산하지 않습니다.".to_owned()
        }
        else
        {
            let revision = uuid(&item["source_revision_id"]).ok_or(Error::Integrity("결과의 입력 개정이 없습니다."))?;
            let document = project.read_revision(revision)?;
            match compare::target(&document, target)
            {
                Some(value) => format!("해석 당시 목표 · {} · 당시 입력과 평가 유지", text(&value["name"])),
                None => "해석 당시 이 목표가 없었습니다. 이 표본은 선택 목표의 판정이 아닙니다.".to_owned(),
            }
        };
        Ok(Some(Original { detail, samples, association }))
    }
}

/// @brief 범위 끝, 누락 자료와 빈 목록에서 순번이 넘어가지 않아야 한다.
pub(super) fn step(position: usize, count: usize, next: bool) -> Option<usize>
{
    if position >= count
    {
        return None;
    }
    if next
    {
        return (position + 1 < count).then_some(position + 1);
    }
    position.checked_sub(1)
}

/// @brief 원본과 채널·표본 위치를 고정하고 S 행렬 이외의 값을 S11로 표시하지 않는다.
pub(super) fn valid_page(detail: &Value, response: &Value, offset: usize) -> bool
{
    let page = &response["page"];
    let samples = rows(&page["samples"]);
    let count = page["total"].as_u64().unwrap_or_default() as usize;
    detail["source"].is_object() && detail["source"] == response["source"]
        && detail["pin"]["dataset_sha256"].is_string() && detail["pin"]["identity_hash"].is_string()
        && detail["pin"] == response["pin"] && page["parameter_kind"] == "S"
        && page["channel"]["row"] == 0 && page["channel"]["column"] == 0
        && page["offset"].as_u64() == Some(offset as u64) && offset < count
        && samples.len() == (count - offset).min(PAGE_SIZE)
        && samples.iter().enumerate().all(|(index, point)|
        {
            point["index"].as_u64() == Some((offset + index) as u64) && point["frequency_hz"].is_number()
        })
}

fn read_samples(project: &Project, detail: &Value, offset: usize) -> Result<Value>
{
    if detail["descriptor"]["parameter_kind"] != "S"
    {
        return Err(Error::Unsupported("선택한 자료에는 S11 원문이 없습니다."));
    }
    let query = PinnedResultQuery::Page { channel: [0, 0], offset, limit: PAGE_SIZE };
    let mut response = project.read_pinned_result(&detail["source"], &detail["pin"], query)?;
    if !valid_page(detail, &response, offset)
    {
        return Err(Error::Integrity("선택한 자료의 해시 또는 S11 표본 위치가 다릅니다."));
    }
    Ok(response["page"].take())
}
