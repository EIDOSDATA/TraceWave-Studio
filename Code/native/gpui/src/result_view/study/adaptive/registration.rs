//! @brief 검증한 과거 전계 연구에서 영역과 출처는 고정하고 새 이름과 예산만 편집한다.

mod actions;
mod layout;
mod values;

#[cfg(test)]
mod tests;

use super::{Selection, Tab, Workspace, control, identity, region_text};
use crate::result_view::{ResultView, measurement::editor::Input};
use gpui::{App, Context, Div, FocusHandle, Pixels, ScrollHandle, Stateful, Window};
use serde_json::Value;
use uuid::Uuid;
use values::{COUNT, FIELDS, Values};

pub(super) use actions::open_button;

/// @brief 입력 검토와 연구 등록은 별도 명령이며 등록만 프로젝트에 기록한다.
struct Review
{
    entered: [String; COUNT],
    values: Values,
    command: Uuid,
}

/// @brief 초기 값과 사용자 입력을 분리하고 창을 떠날 때까지 같은 편집기를 유지한다.
pub(super) struct Draft
{
    source: Uuid,
    seed: Value,
    initial: [String; COUNT],
    inputs: [Input; COUNT],
    scroll: ScrollHandle,
    frame: Uuid,
    review: Option<Review>,
    error: Option<String>,
    closing: Option<bool>,
    cancel: FocusHandle,
    edit: FocusHandle,
    confirm: FocusHandle,
    stay: FocusHandle,
    discard: FocusHandle,
    origin: Option<FocusHandle>,
}

impl Draft
{
    /// @brief 이전 연구에서 저장한 수치를 단위 변환 없이 새 입력에 복제한다.
    fn new(source: Uuid, seed: Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let initial = values::defaults(&seed);
        let scroll = ScrollHandle::new();
        let inputs = std::array::from_fn(|index|
        {
            let (id, label, _) = FIELDS[index];
            Input::new(id, label, initial[index].clone(), 40 + index as isize, &scroll, window, cx)
        });
        Self
        {
            source, seed, initial, scroll, inputs, frame: Uuid::new_v4(), review: None,
            error: None, closing: None, origin: None,
            cancel: cx.focus_handle().tab_index(50).tab_stop(true),
            edit: cx.focus_handle().tab_index(51).tab_stop(true),
            confirm: cx.focus_handle().tab_index(52).tab_stop(true),
            discard: cx.focus_handle().tab_index(54).tab_stop(true),
            stay: cx.focus_handle().tab_index(53).tab_stop(true),
        }
    }

    /// @brief 한글 조합 중인 칸은 미확정으로 남겨 등록과 조용한 폐기를 막는다.
    fn read(&self, cx: &App) -> Result<[String; COUNT], (usize, String)>
    {
        let mut fields = std::array::from_fn(|_| String::new());
        for (i, input) in self.inputs.iter().enumerate()
        {
            fields[i] = input.value(cx).map_err(|_| (i, "한글 입력을 확정한 뒤 검토하세요.".to_owned()))?.to_owned();
        }
        Ok(fields)
    }

    /// @brief 변경한 값이 있을 때만 닫기 확인을 열고 취소 시 원래 위치로 돌아간다.
    fn ask_to_discard(&mut self, close_window: bool, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if self.read(cx).is_ok_and(|fields| fields == self.initial)
        {
            return false;
        }
        if self.closing.is_none()
        {
            self.origin = [&self.cancel, &self.edit, &self.confirm].into_iter()
                .find(|handle| handle.is_focused(window)).cloned()
                .or_else(|| self.inputs.iter().map(|input| input.handle(cx)).find(|handle| handle.is_focused(window)));
        }
        self.closing = Some(close_window);
        self.frame = Uuid::new_v4();
        self.stay.focus(window, cx);
        cx.notify();
        true
    }
}

impl ResultView
{
    /// @brief 열린 전계 편집기를 다른 작업이나 현재 개정 저장 명령으로 교체하지 않는다.
    pub(crate) fn registering_field_study(&self) -> bool
    {
        self.study.adaptive.draft.is_some()
    }

    /// @brief 등록할 때만 이 대화상자가 결과 작업대 위의 입력을 소유한다.
    pub(crate) fn field_registration(&self, width: Pixels, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        self.study.adaptive.draft.as_ref().map(|draft| draft.render(width, cx))
    }
}

impl Workspace
{
    /// @brief Windows 창 닫기도 같은 입력 보호 절차를 거친다.
    pub(crate) fn block_field_registration_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.results.as_mut().and_then(|view| view.study.adaptive.draft.as_mut())
            .is_some_and(|draft| draft.ask_to_discard(true, window, cx))
    }
}
