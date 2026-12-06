//! @brief 선택한 목표의 저장 제약을 검토하고 이전 목표 초안으로 돌아간다.

use super::{TargetBandView, Workspace, control, field, label, project_choices, project_field, rows, section_title, source_status, text};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;

const BOARD_LIMITS: [&str; 4] = [
    "board_width_max",
    "board_height_max",
    "board_diameter_max",
    "board_thickness_max",
];

pub(super) struct TargetConstraints
{
    report: Value,
    return_focus: FocusHandle,
}

impl TargetConstraints
{
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let fields = &self.report["fields"];
        let name = text(&self.report["target_name"]);
        let target_id = text(&self.report["target_id"]);
        let revision = text(&self.report["revision_id"]);
        let selected_profile = field(fields, "manufacturing_profile_id").as_str().unwrap_or_default();
        let profile = project_choices(fields, "manufacturing_profile_id").find(|(id, _)| *id == selected_profile)
            .map_or("지정 안 함", |(_, name)| name);
        let evaluation = if self.report["evaluation_status"] == "not_evaluated"
        {
            "제약 평가 · 미평가"
        }
        else
        {
            "제약 평가 상태 · 미정"
        };
        let quantities = div().id("target-rule-limits").accessibility_id("target-rule-limits")
            .role(Role::Group).aria_label("기판 목표 한계").flex().flex_wrap().gap_2()
            .children(BOARD_LIMITS.into_iter().map(|key| {
                let number_key = format!("{key}.value");
                let title = text(&project_field(fields, &number_key)["label"]);
                let mode = text(field(fields, &format!("{key}.mode")));
                let value = match mode
                {
                    "value" => format!("{} {}", text(field(fields, &number_key)), text(field(fields, &format!("{key}.unit")))),
                    "not_applicable" => "적용 안 함".to_owned(),
                    _ => "한계 미정".to_owned(),
                };
                let status = source_status(text(field(fields, &format!("{key}.status"))));
                div().id(format!("target-rule-{key}")).accessibility_id(format!("target-rule-{key}"))
                    .role(Role::Group).aria_label(title.to_owned()).flex_1().min_w(px(210.))
                    .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("target-rule-{key}-name"), title.to_owned()))
                    .child(label(format!("target-rule-{key}-value"), value))
                    .when(mode == "value", |card| card.child(label(format!("target-rule-{key}-state"), status.to_owned())))
                    .children(rows(field(fields, &format!("{key}.source_refs"))).iter().enumerate().filter_map(|(index, source)| {
                        Some(label(format!("target-rule-{key}-source-{index}"), source.as_str()?.to_owned()))
                    }))
            }));
        let sources = rows(field(fields, "source_refs"));
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("설계 규칙 / 목표 제약"))
            .child(div().flex().child(control("target-constraints-back", "성능 기준으로 돌아가기", 65)
                .track_focus(&self.return_focus)
                .on_click(cx.listener(|view, _, window, cx| view.close_target_constraints(window, cx)))))
            .child(label("target-constraints-target", format!("목표 · {name} · {target_id}")))
            .child(label("target-constraints-revision", format!("저장 개정 {revision}")))
            .child(label("target-constraints-evaluation", evaluation.to_owned()))
            .child(label("target-constraints-manufacturing-profile", format!("연결 제조 규칙 · {profile}")))
            .child(quantities)
            .when(!sources.is_empty(), |panel| panel.child(section_title("제약 출처"))
                .children(sources.iter().enumerate().filter_map(|(index, source)| {
                    Some(label(format!("target-constraints-source-{index}"), source.as_str()?.to_owned()))
                })))
    }
}

impl TargetBandView
{
    pub(super) fn constraints_button(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        control("target-constraints-open", "목표 제약", 105).track_focus(&self.constraints_focus)
            .on_click(cx.listener(|view, _, window, cx| view.open_target_constraints(window, cx)))
    }
}

impl Workspace
{
    fn open_target_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(target) = band.selected()
            {
                match self.project.desktop_saved_target_constraints(band.revision, target)
                {
                    Ok(report) =>
                    {
                        let return_focus = cx.focus_handle().tab_index(65).tab_stop(true);
                        self.scroll.set_offset(Default::default());
                        return_focus.focus(window, cx);
                        band.constraints = Some(TargetConstraints { report, return_focus });
                    }
                    Err(error) => band.edit_error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }

    fn close_target_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            band.constraints = None;
            self.scroll.set_offset(Default::default());
            band.constraints_focus.focus(window, cx);
            cx.notify();
        }
    }
}
