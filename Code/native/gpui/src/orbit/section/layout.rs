//! @brief 적용한 물리 절단평면과 미적용 텍스트, 남기는 방향과 표시 범위를 분리해 읽는다.

use super::*;
use crate::core_display::coordinate_text;
use crate::orbit::controls::action;
use gpui::{KeyDownEvent, Stateful};
use input::Command;

impl Axis
{
    fn plane_title(self) -> &'static str
    {
        match self
        {
            Self::X => "YZ",
            Self::Y => "XZ",
            Self::Z => "XY",
        }
    }
}

impl SectionView
{
    /// @brief 조합 중에는 Enter 또는 Esc를 절단 명령으로 해석하지 않는다.
    pub(in crate::orbit) fn render(&self, envelope: Envelope, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let index = self.axis.index();
        let (low, high) = (envelope.low[index], envelope.high[index]);
        let input = &self.inputs[index];
        let position = self.positions[index];
        let limits = format!("{} 위치 {} mm · 범위 {} ~ {} mm",
            self.axis.title(), coordinate_text(position), coordinate_text(low), coordinate_text(high));
        let direction = if self.keep_high
        {
            "큰 좌표 쪽 유지"
        }
        else
        {
            "작은 좌표 쪽 유지"
        };
        let status = if self.preview
        {
            "절단 미리보기 켜짐"
        }
        else
        {
            "절단 미리보기 꺼짐"
        };
        let guide = if self.preview
        {
            "실선 · 봉인한 표시 메시의 교선"
        }
        else
        {
            "파선 · 절단평면 위치만 표시"
        };
        let applied = match input.value(low, high, cx)
        {
            _ if input.error.is_some() => "입력 적용 대기",
            Some(value) if value == position => "입력과 적용 위치 일치",
            _ => "입력 적용 대기 · 마지막 적용 위치를 표시합니다",
        };
        let command = |slot: usize, button: Stateful<Div>, command, cx: &mut Context<Workspace>|
        {
            self.buttons[slot].track(action(button, cx, move |view, window, cx|
            {
                view.change_cut(command, window, cx);
            }))
        };
        let choice = |id: &'static str, title: &'static str, order: isize, selected: bool|
        {
            control(id, title, order).when(selected, |item|
            {
                item.aria_label(format!("{title} · 선택됨")).bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3))
            })
        };
        let close = action(control("cad-section-close", "단면 닫기", 68), cx, Workspace::toggle_cad_section);
        let axes = [Axis::X, Axis::Y, Axis::Z].into_iter().zip(["cad-section-x", "cad-section-y", "cad-section-z"]);
        div().id("cad-section-controls").accessibility_id("cad-section-controls").role(Role::Group)
            .aria_label("절단평면").w_full().min_w_0().flex().flex_col().gap_1().p_2().bg(rgb(0xffffff))
            .border_1().border_color(rgb(0xd5deea))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(label("cad-section-state", format!("{} 평면 · {status} · {direction}", self.axis.plane_title()))
                    .text_color(rgb(0x1157b3)))
                .child(label("cad-section-guide", format!("{guide} · 원본 형상 유지"))))
            .child(div().flex().flex_wrap().items_center().gap_1()
                .children(axes.enumerate().map(|(i, (axis, id))|
                {
                    let button = choice(id, axis.title(), 60 + i as isize, i == index);
                    command(i, button, Command::Axis(axis), cx)
                }))
                .child(input.reveal.track_input(input.note.clone()).w(px(162.)))
                .child(command(3, control("cad-section-apply", "위치 적용", 64), Command::Apply, cx))
                .child(command(4, choice("cad-section-low", "작은 좌표 쪽 유지", 65, !self.keep_high), Command::Side(false), cx))
                .child(command(5, choice("cad-section-high", "큰 좌표 쪽 유지", 66, self.keep_high), Command::Side(true), cx))
                .child(command(6, layer_control("cad-section-preview".into(), "절단 미리보기", self.preview, 67), Command::Preview, cx))
                .child(self.buttons[7].track(close)))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(label("cad-section-plane", limits))
                .child(label("cad-section-input-state", applied.to_owned()))
                .when_some(input.error.clone(), |row, error|
                {
                    row.child(div().id("cad-section-error").accessibility_id("cad-section-error")
                        .role(Role::Alert).aria_label(error.clone()).px_1().bg(rgb(0xffeeee))
                        .text_color(rgb(0x912622)).child(error))
                }))
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx|
            {
                let Some(section) = workspace.orbit.as_ref().and_then(|orbit| orbit.section.as_ref()) else
                {
                    return;
                };
                let input = section.inputs[section.axis.index()].note.read(cx);
                if event.is_held || input.committed_value().is_none()
                {
                    return;
                }
                match event.keystroke.key.as_str()
                {
                    "enter" if input.focus.is_focused(window) => workspace.change_cut(Command::Apply, window, cx),
                    "escape" => workspace.toggle_cad_section(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
    }
}
