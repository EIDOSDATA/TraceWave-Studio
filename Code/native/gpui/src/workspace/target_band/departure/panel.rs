//! @brief 확인한 항목과 기존 값, 새 입력을 한 표로 읽고 이동·저장 범위를 선택한다.

use super::decision::Decision;
use super::{Context, PendingTargetInput, TargetDeparture, Workspace};
use crate::workspace::input_review::input_detail;
use crate::workspace::{label, section_title};
use gpui::{Div, KeyDownEvent, Role, Stateful, div, prelude::*, rems, rgb};

impl PendingTargetInput
{
    /// @brief 저장 단계에 도달한 편집을 버릴 수 있는 새 초안으로 표시하지 않는다.
    pub(in crate::workspace) fn render(&self, saved: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let token = self.token;
        let title = if self.can_discard()
        {
            "적용하지 않은 입력이 있습니다"
        }
        else
        {
            "적용한 개정을 확인하십시오"
        };
        let refresh_only = saved && self.editor_applied && self.editor_saves();
        let description = if refresh_only
        {
            "변경을 저장했습니다. 같은 편집을 반복하지 않고 화면을 다시 읽습니다."
        }
        else if matches!(self.action, TargetDeparture::OriginalProject)
        {
            if self.can_discard()
            {
                "변경을 적용하면 사본에 저장한 뒤 원래 프로젝트로 돌아갑니다. 입력을 버리면 이 초안만 사라집니다."
            }
            else if self.applied_revision.is_some() && self.error.is_none()
            {
                "아직 저장하지 않은 개정입니다. ‘저장 후 복귀’를 누르면 이 개정을 사본에 저장하고 원래 프로젝트로 돌아갑니다."
            }
            else
            {
                "적용한 명령은 반복하지 않습니다. 사본의 저장과 화면 갱신을 확인한 뒤 원래 프로젝트로 돌아갑니다."
            }
        }
        else if self.can_discard()
        {
            "프로젝트에 반영하기 전입니다. 입력을 버리면 이 초안만 사라집니다."
        }
        else if self.applied_revision.is_some() && self.error.is_none()
        {
            "변경을 적용했지만 아직 저장하지 않았습니다. 저장 후 닫기를 누르면 이 개정이 저장됩니다."
        }
        else
        {
            "이미 적용한 명령은 반복하지 않습니다. 남은 저장 또는 화면 갱신만 다시 확인합니다."
        };
        div().id("target-review-card").accessibility_id("target-review-card").role(Role::Group)
            .aria_label(title).w_full().min_w_0().max_w(rems(54.)).max_h(gpui::relative(1.)).min_h_0()
            .flex().flex_col().gap_3()
            .p_4().border_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff)).text_color(rgb(0x20344c)).text_sm()
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    view.decide_input(token, Decision::Stay, window, cx);
                }
                else if let Some(review) = &view.target_departure
                    && review.token == token && review.scroll_body(event)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(div().flex_none().flex().items_center().gap_2().bg(rgb(0xf4f7fb)).px_2().py_1()
                .child(section_title(title).flex_1().min_w_0())
                .when_some(self.scroll_hint(), |bar, hint| bar.child(hint))
                .child(self.close_button(cx)))
            .child(self.body()
                .when_some(self.error.as_ref(), |view, error|
                {
                    let message = self.save_advice.unwrap_or_else(|| input_detail(error));
                    let accessible = match self.save_advice
                    {
                        Some(advice) => format!("{advice} · {error}"),
                        None => error.clone(),
                    };
                    let notice = div().id("target-review-error").accessibility_id("target-review-error")
                        .role(Role::Alert).aria_label(accessible).flex_none()
                        .border_l_2().border_color(rgb(0x91251e)).bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                        .p_2().child(message.to_owned());
                    view.child(crate::tool_icons::hint(notice, "입력 확인", error, None))
                })
                .child(div().flex_none().flex().flex_wrap().items_center().gap_2()
                    .child(label("target-review-editor", self.title.clone()).text_color(rgb(0x20344c)).font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(label("target-review-action", self.route.clone().unwrap_or_else(|| self.action.description()))))
                .when_some(self.removal.as_ref(), |view, target|
                {
                    let text = if self.can_discard()
                    {
                        format!("삭제 대상 · {target}\n새 개정에서 이 목표를 삭제합니다. 이전 개정과 과거 결과는 유지됩니다. 입력을 버리면 삭제도 취소됩니다.")
                    }
                    else
                    {
                        format!("삭제를 적용한 목표 · {target}\n이전 개정과 과거 결과는 유지됩니다.")
                    };
                    view.child(div().id("target-review-removal").accessibility_id("target-review-removal")
                        .role(Role::Alert).aria_label(text.clone()).flex_none().p_2().border_l_2()
                        .border_color(rgb(0x91251e)).bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(text))
                })
                .when(!self.comparisons.is_empty(), |view| view.child(self.table()))
                .when_some(self.name_object, |view, id|
                {
                    view.child(label("target-review-object", format!("대상 ID {id}")).flex_none())
                })
                .when_some(self.applied_revision, |view, revision|
                {
                    view.child(label("target-review-revision", format!("적용한 개정 {revision}")).flex_none())
                })
                .child(label("target-review-preservation", description.to_owned())
                    .flex_none().bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)).p_2())
            )
            .child(self.actions(refresh_only, cx))
    }

    /// @brief 모든 열과 행에 읽기 순서를 붙이고 기존 자동화 식별자를 유지한다.
    fn table(&self) -> Stateful<Div>
    {
        let after = if self.can_discard()
        {
            "미적용 입력"
        }
        else
        {
            "적용한 입력"
        };
        let headers = [("target-review-field", "항목"), ("target-review-before", "기존 값"), ("target-review-after", after)];
        let header = div().id("target-review-header").role(Role::Row).aria_row_index(0)
            .w_full().grid().grid_cols(3).gap_2().p_2().bg(rgb(0xe8eff7))
            .children(headers.into_iter().enumerate().map(|(index, (id, title))|
            {
                div().id(id).accessibility_id(id).role(Role::ColumnHeader).aria_column_index(index)
                    .aria_label(title).child(title)
            }));
        div().id("target-review-comparison").accessibility_id("target-review-comparison").role(Role::Table)
            .aria_label(format!("{} · 기존 값과 {after}", self.title))
            .aria_row_count(self.comparisons.len() + 1).aria_column_count(3)
            .flex_none().flex().flex_col().gap_1().child(header)
            .children(self.comparisons.iter().enumerate().map(|(index, (name, previous, current))|
            {
                let id = format!("target-review-row-{index}");
                let before = visible(previous);
                let draft = visible(current);
                let cells = [("label", name.as_str()), ("before", before), ("after", draft)];
                div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index + 1)
                    .aria_label(format!("{name} · 기존 값 {before} · {after} {draft}"))
                    .p_2().flex_none().w_full().min_w_0().grid().grid_cols(3).gap_2().border_b_1().border_color(rgb(0xd5deea))
                    .children(cells.into_iter().enumerate().map(|(column, (key, text))|
                    {
                        label(format!("{name}-{key}"), text.to_owned()).role(Role::Cell).aria_column_index(column)
                            .aria_label(text.to_owned()).min_w_0()
                    }))
            }))
    }
}

/// @brief 빈 입력을 사용자가 실제로 입력한 공백이나 미정 선택과 구분한다.
fn visible(value: &str) -> &str
{
    if value.is_empty()
    {
        "빈 입력"
    }
    else
    {
        value
    }
}
