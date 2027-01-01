//! @brief 검토 전에 초안 수량을 그대로 표시하고 값이나 연결이 달라지면 이전 검토를 해제한다.

use super::{Draft, Workspace, status};
use crate::result_view::{matching::schematic, workbench::command};
use gpui::{App, Context, Div, div, prelude::*, rgb};
use serde_json::json;
use tracewave_core::Error;

impl Draft
{
    /// @brief 화면의 원래 순서를 따라 선택한 소자의 입력으로 이동한다.
    pub(super) fn preview(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.elements.is_empty()
        {
            return div().child(status("matching-draft-empty", "입력에서 안테나 방향으로 소자를 추가하십시오. 최대 16개입니다.".into()));
        }
        let parts = self.elements.iter().map(|row|
        {
            json!({
                "name":row.name.value(cx).unwrap_or("입력 조합 중"),
                "kind":row.original["kind"], "connection":row.original["connection"], "state":row.original["state"],
                "value_text":row.value.value(cx).ok(), "value_unit":row.displayed["display_unit"],
            })
        }).collect::<Vec<_>>();
        let mut panel = div().w_full().flex().flex_col().gap_1();
        if self.review.is_none()
        {
            panel = panel.child(schematic::diagram(&parts, "matching-draft-ladder"));
        }
        let buttons = self.elements.iter().enumerate().map(|(index, row)|
        {
            let id = format!("matching-jump-{}", row.position);
            let title = format!("{} · {}", index + 1, row.original["kind"].as_str().unwrap_or_default());
            let focus = row.value.handle(cx);
            let target = super::discard::Target { command: self.requests.controls, index, position: row.position };
            let name = row.name.value(cx).unwrap_or("입력 조합 중");
            let button = crate::workspace::named_control(id, title, 65 + index as isize)
                .aria_label(format!("순서 {} · {name} 값으로 이동", index + 1));
            self.jump[index].track_section(command(button, cx, move |view, _|
            {
                let draft = view.matching.draft.as_ref()?;
                (draft.active(target.command) && target.current(draft)).then(|| focus.clone())
            }))
        });
        let incomplete = parts.iter().filter(|part|
        {
            part["state"] == "connected" && part["value_text"].as_str().is_none_or(|value| value.trim().is_empty())
        }).count();
        panel.child(div().flex().flex_wrap().gap_1().children(buttons))
            .when(incomplete > 0, |panel|
            {
                panel.child(status("matching-draft-incomplete",
                    format!("연결 소자 {incomplete}개 입력 필요 · 값이 미정이면 회로 정의만 저장할 수 있습니다."))
                    .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x865100)))
            })
    }

    /// @brief 한글 조합이 남은 입력을 삭제하거나 단위 변환으로 덮지 않는다.
    pub(super) fn composing(&self, cx: &App) -> bool
    {
        [&self.title, &self.definition_name, &self.input_plane, &self.load_plane].into_iter()
            .chain(self.elements.iter().flat_map(|row| [&row.name, &row.value]))
            .any(|input| input.value(cx).is_err())
    }
}

/// @brief 편집 초안을 다시 이전 값으로 돌려도 중간에 해제된 검토는 재사용하지 않는다.
pub(super) fn changed(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view, project|
    {
        let matching = &mut view.matching;
        let Some(draft) = &mut matching.draft else
        {
            return;
        };
        for row in &mut draft.elements
        {
            row.refresh_rejection(project, draft.revision, cx);
        }
        if !draft.composing(cx)
            && draft.review.as_ref().is_some_and(|review| draft.request(cx).ok().as_ref() != Some(&review.input))
        {
            draft.requests.renew();
            draft.review = None;
            matching.notice = Some((Error::Conflict("회로 입력이 달라졌습니다. 다시 검토하십시오.").to_string(), true));
        }
    });
    cx.notify();
}
