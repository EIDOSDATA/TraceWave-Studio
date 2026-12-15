//! @brief 같은 급전의 코어 진단을 편집 가능한 입력과 묶고 초점이 이동할 때 설명까지 노출한다.

use super::{Input, QUANTITIES, Workspace};
use super::super::{FocusTarget, region_edit::{COORDINATES, diagnostic_coordinate}};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use tracewave_core::Error;
use uuid::Uuid;

#[cfg(test)]
mod tests;
mod direction;

/// @brief 같은 급전의 편집기별로 진단을 표시할 위치와 접근성 이름을 구분한다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::port_view) enum Form
{
    Conditions,
    Region,
    Excitation,
}

/// @brief 절대 경로는 선택한 급전 ID를 대조한다. 숫자 변환 오류만 편집기의 상대 경로를 허용한다.
pub(in crate::workspace::port_view) fn path(error: &Error, port: Uuid) -> Option<&str>
{
    let Error::Diagnostic { code, details, .. } = error else
    {
        return None;
    };
    let field = details["field_path"].as_str()?;
    if let Some(local) = field.strip_prefix(&format!("ports.{port}."))
    {
        return Some(local);
    }
    if *code != "E_UNIT"
    {
        return None;
    }
    field.strip_suffix(".value").or_else(|| field.strip_suffix(".unit"))
}

/// @brief 구간 전체에 대한 진단은 편집 가능한 하한부터, 끝점 쌍의 문제는 끝 좌표부터 안내한다.
fn locate(field: &str, region: bool, editable: impl Fn(usize) -> bool) -> Option<usize>
{
    let index = if region
    {
        if field == "excitation_box"
        {
            return (3..6).chain(0..3).find(|i| editable(*i));
        }
        diagnostic_coordinate(field).map(|pair| pair.0)
            .or_else(|| COORDINATES.iter().position(|(key, _, _)| *key == field))?
    }
    else
    {
        match field
        {
            "validity_hz" => return (1..QUANTITIES.len()).find(|i| editable(*i)),
            "reference_plane" => QUANTITIES.len(),
            _ => QUANTITIES.iter().position(|(key, _)| *key == field)?,
        }
    };
    editable(index).then_some(index)
}

/// @brief 편집기마다 독립된 입력 초점과 경고 위치를 보관한다. 참조 수량에는 탭 정지점을 추가하지 않는다.
pub(in crate::workspace::port_view) struct Feedback
{
    fields: Vec<Option<FocusTarget>>,
    form: Form,
    issue: Option<usize>,
    pub(in crate::workspace::port_view) apply: FocusTarget,
    pub(in crate::workspace::port_view) cancel: FocusTarget,
}

impl Feedback
{
    /// @brief 이탈 확인에서 편집기로 돌아갈 때 코어가 거절한 입력의 원래 행 번호를 유지한다.
    pub(in crate::workspace::port_view) fn issue(&self) -> Option<usize>
    {
        self.issue
    }

    /// @brief 원래 입력의 한글 조합과 탭 순서를 유지한다.
    pub(in crate::workspace::port_view) fn new<'a>(
        inputs: impl Iterator<Item = Option<&'a Input>>, form: Form, order: isize,
        window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        let fields = inputs.map(|item| item.map(|input|
        {
            FocusTarget::observe(input.note.read(cx).focus.clone(), window, cx, |view, window|
            {
                view.inspection_scroll(window.viewport_size().width).unwrap_or(&view.scroll)
            })
        })).collect();
        Self
        {
            fields, form, issue: None,
            apply: FocusTarget::port(order, window, cx),
            cancel: FocusTarget::port(order + 1, window, cx),
        }
    }

    /// @brief 코어가 돌려준 원인과 코드를 유지하고 해당 입력을 다시 선택한다.
    pub(in crate::workspace::port_view) fn reject(
        &mut self, port: Uuid, error: &Error, changed_axis: Option<usize>,
        window: &mut Window, cx: &mut Context<Workspace>,
    ) -> String
    {
        let field = path(error, port);
        let editable = |i: usize| self.fields.get(i).is_some_and(Option::is_some);
        self.issue = changed_axis.filter(|&i|
        {
            self.form == Form::Region && field == Some("excitation_box") && editable(i)
        }).or_else(|| field.and_then(|key| locate(key, self.form == Form::Region, editable)));
        let Some(index) = self.issue else
        {
            return error.to_string();
        };
        if let Some(target) = &self.fields[index]
        {
            target.focus(window, cx);
        }
        let title = if self.form == Form::Region
        {
            COORDINATES[index].2
        }
        else
        {
            QUANTITIES.get(index).map_or("급전 기준면", |(_, name)| *name)
        };
        let Error::Diagnostic { code, message, .. } = error else
        {
            return error.to_string();
        };
        let fix = match (field, *code)
        {
            (Some("resistance"), "E_SCHEMA") => "저항은 0보다 큰 값으로 입력하세요.",
            (Some("validity_hz"), "E_SCHEMA") => "하한을 상한보다 작게 입력하세요.",
            (Some("excitation_box"), "E_PORT") if index < 3 => "끝점과 다른 시작 좌표를 입력하세요.",
            (Some("excitation_box"), "E_PORT") => "시작점과 다른 끝 좌표를 입력하세요.",
            (Some("reference_plane"), "E_SCHEMA") => "기준면을 1~1024자로 입력하세요.",
            _ => *message,
        };
        format!("{title} · {fix} ({code})")
    }

    /// @brief 경고와 원인 입력을 한 단위로 배치해 하단 도크 뒤에 남지 않게 한다.
    pub(in crate::workspace::port_view) fn row(&self, index: usize, content: Div, error: Option<&str>) -> Div
    {
        let Some(Some(target)) = self.fields.get(index) else
        {
            return content;
        };
        target.track_input(div().flex().flex_col().gap_1().min_w_0().child(content)
            .children(self.alert(Some(index), error)))
    }

    /// @brief 연결할 수 없는 진단은 양식 끝에서 한 번만 읽도록 남긴다.
    pub(in crate::workspace::port_view) fn alert(&self, index: Option<usize>, error: Option<&str>) -> Option<gpui::Stateful<Div>>
    {
        let message = error.filter(|_| self.issue == index)?.to_owned();
        let id = match self.form
        {
            Form::Conditions => "port-draft-error",
            Form::Region => "port-region-draft-error",
            Form::Excitation => "port-excitation-draft-error",
        };
        Some(div().id(id).accessibility_id(id).role(Role::Alert).aria_label(message.clone())
            .bg(rgb(0xfff0e8)).text_color(rgb(0x902b10)).rounded_sm().p_1().child(message))
    }
}
