//! @brief 문헌 후보가 요청한 목표의 식별자와 개정을 입력부터 적용 직전까지 대조한다.

use super::{LiteratureView, Workspace, change, label, rows, section_title, string};
use crate::workspace::navigation_control;
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 이름이 같아도 고정한 ID와 개정이 다르면 다른 목표로 취급한다.
pub(super) fn linked_target(targets: &Value, references: &Value) -> Option<String>
{
    match references.as_array()?.as_slice()
    {
        [] => Some("연결 안 함".into()),
        [reference] =>
        {
            let id = reference["id"].as_str()?;
            let revision = reference["revision_id"].as_str()?;
            let target = rows(targets).iter().find(|target| target["id"] == id && target["revision_id"] == revision)?;
            let name = target["name"].as_str()?;
            Some(format!("{name} · ID {id} · 개정 {revision}"))
        }
        _ => None,
    }
}

impl LiteratureView
{
    /// @brief 목록은 검색에 쓰는 원래 이름을 유지하고 선택한 목표의 전체 참조를 별도로 표시한다.
    pub(super) fn target_controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let targets = &self.context["targets"];
        if rows(targets).is_empty()
        {
            return div().child(label("literature-target-empty", "연결할 목표 없음 · 목표 없이 검토 가능".into()));
        }
        let draft = &self.drafts[self.selected];
        let selected = draft.target;
        let heading = if draft.target_size
        {
            "연결할 목표 · ¼파장 계산에 필수"
        }
        else
        {
            "연결할 목표"
        };
        let linked = super::review::target_refs(targets, selected)
            .and_then(|refs| linked_target(targets, &refs))
            .unwrap_or_else(|| "목표 개정을 다시 확인하십시오.".into());
        let controls = div().id("literature-target-choices").accessibility_id("literature-target-choices")
            .role(Role::Group).aria_label("현재 개정의 목표 연결").flex().flex_wrap().gap_1()
            .children(self.target_choices.iter().enumerate().map(|(position, item)|
            {
                let index = position.checked_sub(1);
                let active = index == selected;
                let (id, title, detail) = if let Some(index) = index
                {
                    let target = &targets[index];
                    let name = string(&target["name"]);
                    let identity = string(&target["id"]);
                    let revision = string(&target["revision_id"]);
                    (format!("literature-target-{index}"), name, format!("{name} · ID {identity} · 개정 {revision}"))
                }
                else
                {
                    ("literature-target-none".to_owned(), "연결 안 함", "연결 안 함".to_owned())
                };
                let spoken = if active
                {
                    format!("{detail} · 선택됨")
                }
                else
                {
                    detail
                };
                let button = navigation_control(id, title, 50 + position as isize, active)
                    .focus(|style| style.underline())
                    .aria_label(spoken).text_size(px(13.)).min_w_0()
                    .when(active, |button| button.border_color(rgb(0x1464ce)))
                    .on_click(change(self.review_frame, cx, move |draft| draft.target = index));
                item.track(button)
            }));
        div().flex().flex_col().gap_1()
            .child(section_title(heading).accessibility_id("literature-target-heading"))
            .child(controls)
            .child(label("literature-target-active", format!("현재 선택 · {linked}")).text_size(px(12.)).min_w_0())
    }
}

#[cfg(test)]
mod tests
{
    use super::linked_target;
    use serde_json::json;

    /// @brief 입력 순서나 이름에 의존하지 않고 검토 요청의 목표만 찾아 표시한다.
    #[test]
    fn literature_preview_requires_exact_target_revision()
    {
        let targets = json!([{"id":"a","revision_id":"r0","name":"목표"}, {"id":"b","revision_id":"r1","name":"목표"}]);
        let reference = json!([{"id":"b","revision_id":"r1"}]);
        assert_eq!(linked_target(&targets, &reference).as_deref(), Some("목표 · ID b · 개정 r1"));
        assert!(linked_target(&targets, &json!([{"id":"b","revision_id":"r0"}])).is_none());
        assert!(linked_target(&targets, &json!(null)).is_none());
        assert_eq!(linked_target(&targets, &json!([])).as_deref(), Some("연결 안 함"));
    }
}
