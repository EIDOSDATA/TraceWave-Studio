//! @brief 화면에는 1부터 센 표본 번호를 표시하고 원문 조회에만 0부터 센 인덱스를 사용한다.

mod controls;

#[cfg(test)]
mod tests;

use super::{FieldView, PlaneImage, Project, Value, samples::Region};
use crate::note::Note;
use gpui::{App, Entity, FocusHandle};
use std::cell::OnceCell;

const IDS: [&str; 4] = [
    "field-roi-u-start", "field-roi-u-count", "field-roi-v-start", "field-roi-v-count",
];

/// @brief 같은 성분과 평행한 단면에서는 입력 초안과 마지막으로 요청한 범위를 따로 유지한다.
pub(super) struct Editor
{
    pub(super) applied: Region,
    dimensions: [usize; 2],
    axes: [String; 2],
    inputs: OnceCell<[Entity<Note>; 4]>,
    issue: Option<String>,
}

/// @brief 범위가 잘못된 입력 한 곳을 안내하고 다른 세 값은 그대로 둔다.
#[derive(Debug, PartialEq)]
struct Issue
{
    index: usize,
    message: String,
}

impl Editor
{
    pub(super) fn new([width, height]: [usize; 2], axes: [&str; 2]) -> Option<Self>
    {
        let applied = Region::initial(width, height);
        applied.fits(width, height).then(|| Self
        {
            applied,
            dimensions: [width, height],
            axes: axes.map(str::to_ascii_uppercase),
            inputs: OnceCell::new(),
            issue: None,
        })
    }

    /// @brief 시작 표본은 축의 첫 번째부터, 개수는 해당 시작점에서 남은 표본까지 허용한다.
    fn parse(&self, draft: [Option<&str>; 4]) -> Result<Region, Issue>
    {
        let number = |index: usize, max: usize| -> Result<usize, Issue>
        {
            let text = draft[index].ok_or_else(|| Issue
            {
                index, message: "입력 조합을 마친 뒤 영역을 조회하세요.".to_owned(),
            })?.trim();
            let axis = &self.axes[index / 2];
            let name = if index % 2 == 0 { "시작 번호" } else { "표본 수" };
            if text.bytes().all(|byte| byte.is_ascii_digit())
                && let Ok(value) = text.parse::<usize>()
                && (1..=max).contains(&value)
            {
                return Ok(value);
            }
            Err(Issue { index, message: format!("{axis}축 {name}에 1부터 {max}까지의 정수를 입력하세요.") })
        };
        let [width, height] = self.dimensions;
        let u_start = number(0, width)? - 1;
        let u_count = number(1, width - u_start)?;
        let v_start = number(2, height)? - 1;
        let v_count = number(3, height - v_start)?;
        Ok(Region { u_start, u_count, v_start, v_count })
    }
}

impl PlaneImage
{
    /// @brief 한 축의 끝을 잘라낸 경우에도 색상 눈금이 현재 관심 영역에만 적용됨을 표시한다.
    pub(super) fn is_subset(&self) -> bool
    {
        self.dimensions != [self.u.len(), self.v.len()]
    }

    /// @brief 편집 중인 범위와 실제로 화면에 남아 있는 표본 번호를 구별한다.
    pub(super) fn selected_range(&self, u: &str, v: &str) -> String
    {
        let r = self.region;
        if self.is_subset()
        {
            format!("표시 범위 · {u} {}~{}번 · {v} {}~{}번",
                r.u_start + 1, r.u_start + r.u_count, r.v_start + 1, r.v_start + r.v_count)
        }
        else
        {
            "전체 단면 표시".to_owned()
        }
    }
}

/// @brief 표시 범위끼리 겹치는 같은 원문 표본은 영역을 넓히거나 줄여도 그대로 가리킨다.
fn move_selection(previous: Region, marker: usize, next: Region) -> Option<usize>
{
    let u = (previous.u_start + marker % previous.u_count).checked_sub(next.u_start)?;
    let v = (previous.v_start + marker / previous.u_count).checked_sub(next.v_start)?;
    (u < next.u_count && v < next.v_count).then(|| v * next.u_count + u)
}

impl FieldView
{
    /// @brief 단면을 바꿔 이미 화면에서 사라진 입력란의 조회 요청을 무시한다.
    fn query_region(&mut self, fields: &[Entity<Note>; 4], all: bool, project: &Project,
        detail: &Value, cx: &mut App) -> Option<FocusHandle>
    {
        let editor = self.editor.as_mut()?;
        if editor.inputs.get()? != fields
        {
            return None;
        }
        let draft = fields.each_ref().map(|field| field.read(cx).committed_value());
        let request = if all && draft.iter().all(Option::is_some)
        {
            Ok(Region::full(editor.dimensions[0], editor.dimensions[1]))
        }
        else
        {
            editor.parse(draft)
        };
        let next = match request
        {
            Ok(region) => region,
            Err(issue) =>
            {
                editor.issue = Some(issue.message);
                return Some(fields[issue.index].read(cx).focus.clone());
            }
        };
        let selection = self.image.as_ref().and_then(|image| move_selection(image.region, self.marker, next));
        editor.issue = None;
        editor.applied = next;
        if all
        {
            editor.restore(cx);
        }
        self.read_slice(project, detail);
        if self.image.is_some()
        {
            self.set_marker(selection.unwrap_or_default());
        }
        self.chart_handle()
    }
}
