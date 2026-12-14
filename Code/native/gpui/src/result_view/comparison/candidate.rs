//! @brief 비교 슬롯에서 선택한 후보의 출처를 다시 확인하고 독립 편집 사본의 검토로 연결한다.

use super::{ComparisonView, Workspace, array, same_result};
use crate::result_view::status;
use crate::workspace::control;
use gpui::{AccessibleAction, Context, Div, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use std::rc::Rc;
use tracewave_core::Project;

/// @brief 연구와 순번, 결과 식별자와 자료 해시가 모두 같은 경우에만 검토를 허용한다.
pub(super) fn matches_context(slot: &Value, context: &Value) -> bool
{
    let source = &slot["source"];
    source["kind"] == "sweep" && source["study_id"].is_string() && source["index"].is_u64()
        && source["study_id"] == context["study_id"] && source["index"] == context["index"]
        && context["eligibility"]["can_select"] == true
        && same_result(slot, &json!({"source":context["source"],"pin":context["source_pin"]}))
}

/// @brief 접수 대기 중인 이전 사본의 영수증을 새 후보의 검토와 섞지 않는다.
fn candidate_context(project: &Project, slot: &Value) -> Result<Value, String>
{
    if project.recover_sweep_selection().map_err(|error| error.to_string())?.is_some()
    {
        return Err("설계 스윕에서 이전 채택 접수를 먼저 확인하십시오.".to_owned());
    }
    let source = &slot["source"];
    let query = json!({"study_id":source["study_id"], "index":source["index"]});
    let context = project.sweep_selection_context(&query).map_err(|error| error.to_string())?;
    if !matches_context(slot, &context)
    {
        let message = array(&context["eligibility"]["issues"]).iter()
            .find_map(|issue| issue["message_ko"].as_str())
            .unwrap_or("후보의 원본이나 봉인한 자료가 달라졌습니다. 비교할 결과를 다시 선택하십시오.");
        return Err(message.to_owned());
    }
    Ok(context)
}

impl ComparisonView
{
    /// @brief 화면에 표시한 슬롯만 검토 대상으로 삼고 목록의 예비 선택은 읽지 않는다.
    pub(super) fn candidates(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let ids = [("comparison-adopt-a", "A 후보 채택 검토"), ("comparison-adopt-b", "B 후보 채택 검토")];
        let mut buttons = div().flex().flex_wrap().items_center().gap_2();
        let mut found = false;
        for (slot, (id, title)) in ids.into_iter().enumerate()
        {
            let original = &self.original[slot];
            if original["source"]["kind"] != "sweep" || original["record_ref"].is_object()
            {
                continue;
            }
            found = true;
            let pinned = json!({"source":original["source"],"pin":original["pin"]});
            let generation = self.pages.generation;
            let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
            {
                begin(workspace, slot, &pinned, generation, window, cx);
            }));
            let click = activate.clone();
            let button = control(id, title, 108 + slot as isize)
                .on_click(move |_, window, cx| click(&(), window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx));
            buttons = buttons.child(self.adoption[slot].track(button));
        }
        found.then(|| div().flex().flex_col().gap_2().p_2().bg(rgb(0xeaf3ff))
            .child(status("comparison-candidate-adoption",
                "후보를 선택해도 현재 설계는 유지됩니다. 변경 내용을 검토하고 새 편집 사본으로 채택할 수 있습니다.".to_owned()))
            .child(buttons))
    }
}

/// @brief 검토 진입 시 편집 중인 다른 입력과 비교 페이지를 그대로 유지한다.
fn begin(
    workspace: &mut Workspace, slot: usize, pinned: &Value, generation: uuid::Uuid, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view, project|
    {
        if view.tab != crate::result_view::Tab::Compare || !view.comparison.permits_action(generation)
        {
            return None;
        }
        let result = if view.has_edit_draft()
        {
            Err("현재 열린 편집 초안을 먼저 적용하거나 닫으십시오.".to_owned())
        }
        else if !same_result(&view.comparison.original[slot], pinned)
        {
            Err("비교 원본이 바뀌었습니다. 채택할 후보를 다시 확인하십시오.".to_owned())
        }
        else
        {
            candidate_context(project, pinned)
        };
        Some(match result
        {
            Ok(context) =>
            {
                view.comparison.adoption_error = None;
                let origin = view.comparison.adoption[slot].handle();
                view.sweep.review_comparison(context, origin, project, &scroll, window, cx)
            }
            Err(message) =>
            {
                view.comparison.adoption_error = Some(message);
                view.comparison.alert.handle()
            }
        })
    }).flatten();
    if let Some(handle) = focus
    {
        handle.focus(window, cx);
    }
    cx.notify();
}
