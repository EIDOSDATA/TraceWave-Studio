//! @brief 확인한 항목과 기존 값, 새 입력을 한 표로 읽고 이동·저장 범위를 선택한다.

use super::decision::Decision;
use super::{Context, Editor, Owner, PendingTargetInput, TargetDeparture, Workspace};
use crate::workspace::input_review::input_detail;
use crate::workspace::{label, section_title};
use gpui::{Div, KeyDownEvent, Role, Stateful, div, prelude::*, rems, rgb};

/// @brief 조건 이름 안의 숫자나 구분자는 보존하고 맨 끝에 덧붙인 기준 조건 ID만 줄인다.
fn condition_caption(owner: Option<Owner>, title: &str) -> Option<String>
{
    let owner = owner.filter(|owner| matches!(owner.editor, Editor::SolverGrid | Editor::SolverTermination))?;
    let (name, id) = title.rsplit_once(" · ")?;
    (id == owner.object.to_string()).then(|| format!("{name} · {}", &id[..8]))
}

impl PendingTargetInput
{
    /// @brief 전체 식별자는 접근성 이름·값과 도움말에 유지한다.
    fn editor_caption(&self) -> Stateful<Div>
    {
        let Some(caption) = condition_caption(self.owner, &self.title) else
        {
            return label("target-review-editor", self.title.clone());
        };
        let caption = label("target-review-editor", caption).min_w_0().max_w_full()
            .aria_label(self.title.clone()).aria_value(self.title.clone());
        crate::tool_icons::hint(caption, "기준 조건", &self.title, None)
    }

    /// @brief 저장 단계에 도달한 편집을 버릴 수 있는 새 초안으로 표시하지 않는다.
    pub(in crate::workspace) fn render(&self, workspace: &Workspace, cx: &mut Context<Workspace>) -> Stateful<Div>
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
        let saved = workspace.project.head() == workspace.project.saved_revision();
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
            "미저장 개정입니다. ‘저장 후 닫기’로 이 개정을 저장하세요."
        }
        else
        {
            "적용을 반복하지 않고 저장 또는 화면 갱신만 다시 시도합니다."
        };
        div().id("target-review-card").accessibility_id("target-review-card").role(Role::Group)
            .aria_label(title).w_full().min_w_0().max_w(rems(54.)).max_h(gpui::relative(1.)).min_h_0()
            .flex().flex_col().gap_3()
            .px_4().py_3().border_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff)).text_color(rgb(0x20344c)).text_sm()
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
            .child(div().flex_none().flex().flex_col().bg(rgb(0xf4f7fb)).px_2().py_1()
                .child(div().flex().items_center().gap_2()
                    // @brief 제목이 한두 글자씩 꺾이기 전에 스크롤 안내를 다음 줄로 넘긴다.
                    .child(div().flex_1().min_w_0().flex().flex_wrap().items_center().gap_x_2()
                        .child(section_title(title).flex_grow(1.))
                        .when_some(self.scroll_hint(), |bar, hint| bar.child(hint)))
                    .child(self.close_button(cx)))
                .child(workspace.project_identity("target-review-project", "target-review-saved", "target-review-unsaved")
                    .flex_none().pb_1()))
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
                        .px_2().py_1().child(message.to_owned());
                    view.child(crate::tool_icons::hint(notice, "입력 확인", error, None))
                })
                .child(div().flex_none().flex().flex_wrap().items_center().gap_1()
                    .child(self.editor_caption().text_color(rgb(0x20344c)).font_weight(gpui::FontWeight::SEMIBOLD))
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
                .when_some(self.object_id, |view, id|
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
        crate::workspace::input_review::comparison_table("target-review", &self.title, after, &self.comparisons)
    }
}

/// @brief 이름에 포함된 구분자와 다른 편집기의 식별자는 변경하지 않는다.
#[test]
fn solver_caption_shortens_only_the_matching_source()
{
    let id = uuid::Uuid::from_u128(0x82f4aa0ac3bf4eca8b3ac100b5b92bbf);
    let owner = Owner { editor: Editor::SolverGrid, object: id, command: uuid::Uuid::nil(), revision: uuid::Uuid::nil() };
    let title = format!("새 격자 조건 · 기준 검수 · 국부 우선순위 · {id}");
    assert_eq!(condition_caption(Some(owner), &title).as_deref(), Some("새 격자 조건 · 기준 검수 · 국부 우선순위 · 82f4aa0a"));
    assert_eq!(condition_caption(Some(Owner { editor: Editor::SolverTermination, ..owner }), &title), condition_caption(Some(owner), &title));
    assert_eq!(condition_caption(Some(Owner { editor: Editor::ObjectName, ..owner }), &title), None);
    assert_eq!(condition_caption(Some(owner), "새 격자 조건 · 기준 보존 · 82f4aa0a"), None);
    assert_eq!(condition_caption(None, &title), None);
}
