//! @brief 저장 당시의 원문 출처, 입력 경로와 매개변수 참조를 함께 검토한다.

use super::{
    QUANTITIES, SourcesView, Value, Workspace, control, controls::command, field, input_status,
    label, quantity_value, rows, section_title, text,
};
use gpui::{Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb};

impl SourcesView
{
    /// @brief 상세가 닫힌 뒤에도 같은 버튼의 접근성 초점을 유지한다.
    pub(super) fn details_toggle(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let title = match self.show_details
        {
            true => "출처 상세 접기",
            false => "출처 상세 열기",
        };
        let button = control("port-source-details-open", title, 95).aria_expanded(self.show_details);
        command(self.generation, button, cx, toggle)
    }

    /// @brief 수량별 출처가 없는 경우와 입력 자체가 없는 경우를 구분한다.
    pub(super) fn details(&self, port: &Value, revision: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let heading = div().id("port-source-details-heading").accessibility_id("port-source-details-heading")
            .role(Role::Group).aria_label("저장 급전 출처 상세").aria_description("Esc로 출처 상세 닫기")
            .p_1().border_1().border_color(rgb(0xd5deea)).focus(|style| style.border_color(rgb(0x1464ce)))
            .child(section_title("저장 급전 출처 상세 · Esc 닫기").text_sm());
        let generation = self.generation;
        let close = command(generation, control("port-source-details-close", "출처 상세 닫기", 97), cx, toggle);
        div().w_full().min_w_0().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd5deea))
            .child(self.details_heading.track_section(heading))
            .child(label("port-source-revision", format!("입력 개정 {}", text(revision))))
            .child(label("port-source-port-id", format!("급전 ID {}", text(&port["id"]))))
            .child(div().flex().flex_col().gap_1()
                .child(section_title("저장 급전 기준면").text_sm())
                .child(label("port-source-plane-value", text(&port["reference_plane"]).to_owned()))
                .child(label("port-source-plane-path", format!("입력 경로 ports.{}.reference_plane", text(&port["id"])))))
            .child(div().flex().flex_wrap().gap_1().children(QUANTITIES.into_iter().map(|(key, title)|
                quantity(port, key, title))))
            .when(!rows(&port["adoption_evidence"]).is_empty(), |panel| panel.child(self.adoption(port)))
            .child(self.close_button.track(close))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && !event.is_held
                    && workspace.port_view.as_ref().is_some_and(|view|
                        view.reference_page() && view.sources.show_details && view.sources.generation == generation)
                {
                    toggle(workspace, window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

/// @brief 저장된 수치와 입력 방식, 출처 및 전체 입력 경로를 한 묶음으로 표시한다.
fn quantity(port: &Value, key: &str, title: &str) -> Div
{
    let refs = rows(&port["sources"][key]);
    let method = match field(port, &format!("{key}.mode")).as_str()
    {
        Some("value") => "직접 입력",
        Some("parameter") => "매개변수 참조",
        _ => "미정",
    };
    let parameter = field(port, &format!("{key}.parameter_id")).as_str().filter(|value| !value.is_empty());
    let value = quantity_value(port, key);
    let status = input_status(port, key);
    let caption = if value == method && method == status
    {
        value
    }
    else
    {
        format!("{value} · {method} · {status}")
    };
    // 같은 급전의 저항과 대역 양끝을 먼저 대조한 뒤 긴 경로와 매개변수 ID를 확인한다.
    div().flex_1().min_w(px(196.)).max_w_full().flex().flex_col().gap_1().p_1().bg(rgb(0xf5f8fc))
        .child(section_title(format!("{title} 출처")).text_sm())
        .child(label(format!("port-source-{key}-value"), caption).text_xs())
        .when(refs.is_empty(), |row| row.child(label(format!("port-source-{key}-empty"), "미지정".to_owned())))
        .children(refs.iter().enumerate().filter_map(|(index, record)|
        {
            Some(label(format!("port-source-{key}-{index}"), record.as_str()?.to_owned()))
        }))
        .child(label(format!("port-source-{key}-path"), format!("입력 경로 ports.{}.{key}", text(&port["id"]))).text_xs())
        .when_some(parameter, |row, id| row.child(label(format!("port-source-{key}-parameter"), format!("매개변수 ID {id}"))))
}

/// @brief 상세 제목에서 Esc를 누르거나 닫기를 선택하면 열었던 단추로 돌아간다.
fn toggle(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let Some(view) = &mut workspace.port_view
    {
        let details = &mut view.sources;
        details.generation = super::Uuid::new_v4();
        details.show_details = !details.show_details;
        if details.show_details
        {
            details.details_heading.focus(window, cx);
        }
        else
        {
            details.details_button.focus(window, cx);
        }
        cx.notify();
    }
}
