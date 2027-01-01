//! @brief 저장 목표 선택과 기존 생성·이름 변경·삭제 초안을 이력 표 왼쪽에 연결한다.

use super::{
    BandEdit, Evidence, TargetBandView, Workspace, control, focus::command, label, navigation_control, rows,
    section_title, text, uuid,
};
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use serde_json::Value;

impl TargetBandView
{
    /// @brief 선택한 목표만 편집기로 넘기고 사용자가 입력한 값과 이탈 확인은 기존 편집기에서 관리한다.
    pub(super) fn choices(&self, view: &Evidence, band: &Value, cx: &mut Context<Workspace>) -> (Div, Option<Div>)
    {
        let mut current = None;
        let samples = view.pair.as_ref().is_ok_and(|changes| changes.iter().any(|change| change.sample));
        let mut list = div().min_w_0().flex().flex_col().gap_2().p_2()
            .border_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .child(section_title("설계 목표").text_sm())
            .child(label("target-history-list-header", "이름과 대역".to_owned()));
        for (index, item) in rows(&band["items"]).iter().enumerate()
        {
            let Some(target) = uuid(&item["id"]) else
            {
                continue;
            };
            let title = text(&item["label"]);
            let summary = text(&item["summary"]);
            let active = view.target == target;
            let button = navigation_control(format!("target-band-option-{target}"), title, 70 + index as isize, active)
                .text_sm().border_color(rgb(0xd5deea));
            let button = command(button, view, cx, move |workspace, window, cx|
            {
                workspace.select_saved_target(target, cx);
                let band = workspace.target_band.as_mut()?;
                band.prepare_evidence(&workspace.project, window, cx);
                let selected = band.evidence.as_ref()?;
                (selected.target == target).then(|| selected.focus.targets[index].handle())
            });
            let range = div().text_xs().text_color(rgb(0x425970)).child(summary.to_owned());
            if active && samples
            {
                // 같은 정지점을 중복 등록하지 않고 선택한 목표와 변경 전후를 한 화면에 둔다.
                current = Some(view.focus.targets[index].track_section(button.aria_description(summary.to_owned())));
                list = list.child(div().flex().flex_col().bg(rgb(0xdceaf8)).p_1()
                    .child(label("target-history-active", format!("{title} · 선택됨"))).child(range));
            }
            else
            {
                list = list.child(view.focus.targets[index].track(button.w_full().flex().flex_col().child(range)));
            }
        }
        if view.head != view.saved
        {
            return (list.child(label("target-history-edit-pending", "적용한 편집을 저장하거나 복구한 뒤 목표를 다시 편집할 수 있습니다.".to_owned())),current);
        }
        let actions = div().id("target-band-actions").accessibility_id("target-band-actions").role(Role::Group)
            .aria_label("선택 목표 편집").flex().flex_wrap().gap_1()
            .child(control("target-band-create", "새 목표", 102).track_focus(&self.creation_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.open_target_creation(window, cx))))
            .child(control("target-band-rename", "이름 변경", 105).track_focus(&self.rename_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.begin_target_band_edit(BandEdit::Rename, window, cx))))
            .child(control("target-band-remove", "목표 삭제", 106).track_focus(&self.remove_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.begin_target_band_edit(BandEdit::Remove, window, cx))));
        (list.child(actions)
            .child(label("target-history-edit-policy", "선택한 목표만 편집합니다. 적용 전에는 이동할 때 초안을 확인합니다.".to_owned())),current)
    }
}
