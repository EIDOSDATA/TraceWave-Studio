//! @brief 원본 이름은 목록과 속성에 두고 독립 그래프에는 고정 번호와 단위만 표시한다.

use super::{Axis, COLORS, ComparisonView, Curve, controls::Action};
use crate::result_view::{network::overlay_plot, status};
use crate::workspace::{Workspace, named_control, named_control_frame};
use gpui::{Context, Div, Role, div, prelude::*, rgb};

impl ComparisonView
{
    /// @brief 접은 목록과 숨긴 곡선을 구분하고 서로 다른 단위는 다른 축에 그린다.
    pub(in crate::result_view::comparison) fn curve_panel(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let curves = &self.curves;
        let library = &curves.library;
        let count = library.slots.iter().flatten().count();
        let mut panel = div().id(format!("curves-{}", curves.generation))
            .w_full().min_w_0().flex().flex_col().gap_1();
        if let Some(message) = &curves.notice
        {
            let alert = div().id("comparison-curve-notice").accessibility_id("comparison-curve-notice")
                .role(Role::Alert).aria_label(message.clone()).p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x80440b))
                .border_1().border_color(rgb(0xfff6e6)).focus(|style| style.border_color(rgb(0x80440b)))
                .child(message.clone());
            panel = panel.child(curves.alert.track_section(alert));
        }
        if count == 0
        {
            return curves.notice.as_ref().map(|_| div().child(panel));
        }
        let shown = library.visible();
        let title = format!("고정 {count}개 · 표시 {shown}개 · 최대 8개");
        panel = panel.child(div().flex().items_center().justify_between().flex_wrap().gap_1()
            .child(status("comparison-curve-count", title).text_color(rgb(0x20344c)))
            .child(div().flex().flex_wrap().gap_1().children(self.open_curve(cx)).child(self.fold_curves(cx))));
        if !curves.folded
        {
            for (slot, entry) in library.slots.iter().enumerate()
            {
                if let Some(curve) = entry
                {
                    panel = panel.child(self.curve_row(slot, curve, cx));
                }
            }
        }
        if shown == 0
        {
            panel = panel.child(status("comparison-curves-hidden", "모든 곡선을 숨겼습니다. 목록에서 표시할 곡선을 고르세요.".to_owned()));
        }
        for axis in Axis::ALL
        {
            let lines = library.lines(axis);
            if !lines.is_empty()
            {
                let (kind, unit) = axis.labels();
                panel = panel.child(overlay_plot(lines, kind, unit));
            }
        }
        Some(div().w_full().min_w_0().child(panel).child(status("comparison-curve-policy",
            "각 곡선은 원본 주파수를 사용합니다. 차이는 아래 A·B의 공통 표본에서만 계산합니다.".to_owned())
            .p_2().bg(rgb(0xeaf3ff))))
    }

    /// @brief 긴 이름은 행에서만 줄이고 접근성 이름과 오른쪽 속성에는 전체를 제공한다.
    fn curve_row(&self, slot: usize, curve: &Curve, cx: &mut Context<Workspace>) -> Div
    {
        let number = slot + 1;
        let order = 47 + 3 * slot as isize;
        let (state, toggle) = if curve.visible
        {
            ("표시 중", "숨기기")
        }
        else
        {
            ("숨김", "표시")
        };
        let active = self.curves.library.selected == Some(slot);
        let channel = curve.channel_name();
        let name = curve.name();
        let mut label = format!("{number}번 · {name} · {channel} · {state}");
        if active
        {
            label.push_str(" · 선택됨");
        }
        let id = format!("comparison-curve-{number}");
        let button = named_control_frame(format!("{id}-select"), label, order)
            .flex().w_full().min_w_0().items_center().gap_2().text_sm()
            .when(active, |button| button.bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)))
            .child(div().flex_none().text_color(rgb(COLORS[slot])).child(format!("{number} · {channel}")))
            .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
            .child(div().flex_none().text_xs().child(state));
        let show = named_control(format!("{id}-toggle"), toggle, order + 1).aria_label(format!("{number}번 곡선 {toggle}"));
        let remove = named_control(format!("{id}-remove"), "빼기", order + 2).aria_label(format!("{number}번 곡선 목록에서 빼기"));
        div().w_full().min_w_0().flex().items_center().gap_1()
            .child(self.curve_action(button, slot, Action::Select, cx).flex_1())
            .child(self.curve_action(show, slot, Action::Visibility, cx).flex_none())
            .child(self.curve_action(remove, slot, Action::Remove, cx).flex_none())
    }

    /// @brief 개정과 지문은 왼쪽의 예비 선택과 관계없이 그래프에서 고정한 자료에서 읽는다.
    pub(in crate::result_view::comparison) fn curve_properties(&self) -> Option<Div>
    {
        let library = &self.curves.library;
        let slot = library.selected?;
        let curve = library.slots[slot].as_ref()?;
        let revision = curve.detail["source_revision"]["id"].as_str().unwrap_or("미정");
        let digest = curve.detail["pin"]["dataset_sha256"].as_str().unwrap_or("미정");
        let first = curve.points.first()?.0;
        let last = curve.points.last()?.0;
        let count = curve.points.len();
        let missing = curve.points.iter().filter(|point| point.1.is_none()).count();
        let visibility = if curve.visible
        {
            "표시 중"
        }
        else
        {
            "숨김"
        };
        let mut panel = div().min_w_0().p_2().flex().flex_col().gap_1().bg(rgb(0xf4f7fb))
            .child(status("comparison-curve-selected", format!("{}번 · {} · {visibility}", slot + 1, curve.channel_name()))
                .text_color(rgb(0x20344c)))
            .child(status("comparison-curve-name", curve.name().to_owned()))
            .child(status("comparison-curve-plane", curve.plane()))
            .child(status("comparison-curve-span", format!("{first}–{last} Hz")))
            .child(status("comparison-curve-samples", format!("원본 {count}점 · 미표시 {missing}점")));
        if let Some((frequency, _)) = curve.points.iter().find(|point| point.1.is_none())
        {
            panel = panel.child(status("comparison-curve-gap", format!("첫 미표시 {frequency} Hz")));
        }
        Some(panel.child(status("comparison-curve-revision", format!("입력 개정 {revision}")).text_xs())
            .child(status("comparison-curve-digest", format!("자료 SHA-256\n{digest}")).text_xs()))
    }
}
