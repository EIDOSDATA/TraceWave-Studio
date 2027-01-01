//! @brief 입력에서 안테나까지 원본에 저장된 순서로 외부 이상 회로의 기호와 수량을 표시한다.

mod symbol;
#[cfg(test)]
mod tests;

use super::{MatchingView, array, connection_name, show, state_name, status};
use gpui::{Div, Role, canvas, div, prelude::*, px, rgb};
use serde_json::Value;
use symbol::Symbol;

const PER_LINE: usize = 4;

/// @brief 사용자가 지정한 이름과 단위를 바꾸지 않고 빈 값과 조합 중인 값을 구분한다.
fn quantity(element: &Value) -> String
{
    let unit = show(&element["value_unit"]);
    match element["value_text"].as_str()
    {
        Some(value) if value.trim().is_empty() => format!("미정 · {unit}"),
        Some(value) => format!("{value} {unit}"),
        None => "입력 조합 중".to_owned(),
    }
}

/// @brief 연결된 소자의 미정값만 검사를 막는다. 개방·단락과 미실장은 코어의 회로 상태를 유지한다.
pub(super) fn missing(elements: &[Value]) -> Option<usize>
{
    elements.iter().position(|part|
    {
        part["state"] == "connected" && part["value"]["value_si"].is_null()
    })
}

/// @brief 회로도는 긴 이름에 의해 선의 높이가 달라지지 않도록 하고 전체 이름과 값은 접근성 이름에 제공한다.
fn cell(element: &Value, index: usize, scope: &str) -> gpui::Stateful<Div>
{
    let name = show(&element["name"]);
    let kind = show(&element["kind"]);
    let state = show(&element["state"]);
    let topology = show(&element["connection"]);
    let connection = connection_name(topology);
    let description = state_name(state);
    let display = quantity(element);
    let missing = state == "connected" && element["value_text"].as_str().is_none_or(|value| value.trim().is_empty());
    let caption = format!("{name} · {connection} {kind} · {description} · {display}");
    let id = format!("{scope}-{index}");
    let shunt = topology == "shunt";
    let symbol = Symbol::read(kind, state).filter(|_| matches!(topology, "series" | "shunt"));
    let summary = if state == "connected"
    {
        display
    }
    else
    {
        description.to_owned()
    };
    let ink = if missing
    {
        0x994500
    }
    else
    {
        0x20344c
    };
    div().id(id.clone()).accessibility_id(id).role(Role::Image).aria_label(caption.clone()).aria_value(caption)
        .min_w_0().flex().flex_col().text_size(gpui::rems(0.75)).text_center()
        .text_color(rgb(ink))
        .child(div().w_full().truncate().child(format!("{} · {name}", index + 1)))
        .child(div().w_full().h(px(74.)).child(canvas(|_, _, _| {}, move |bounds, _, window, _|
        {
            if let Some(glyph) = symbol
            {
                glyph.paint(bounds, window, shunt, missing);
            }
        }).size_full()))
        .child(div().w_full().truncate().child(format!("{connection} {kind}")))
        .child(div().w_full().truncate().child(summary))
}

/// @brief 한 줄에 네 소자씩 놓고 이어지는 연결점의 번호가 일치하도록 표시한다.
pub(super) fn diagram(elements: &[Value], scope: &'static str) -> Div
{
    let mut body = div().id(scope).accessibility_id(scope).role(Role::Group)
        .aria_label(format!("입력에서 안테나 부하 방향 · 이상 소자 {}개", elements.len()))
        .w_full().flex().flex_col().gap_2().p_2().bg(rgb(0xf7faff)).border_1().border_color(rgb(0xd5deea));
    for (row, line) in elements.chunks(PER_LINE).enumerate()
    {
        let start = row * PER_LINE;
        let end = start + line.len();
        let (left, incoming) = if start == 0
        {
            (format!("{scope}-in"), "입력".to_owned())
        }
        else
        {
            (format!("{scope}-after-{start}"), format!("접속점 {start}"))
        };
        let (right, outgoing) = if end == elements.len()
        {
            (format!("{scope}-load"), "안테나 부하".to_owned())
        }
        else
        {
            (format!("{scope}-before-{end}"), format!("접속점 {end}"))
        };
        body = body.child(div().w_full().flex().justify_between().items_center()
            .child(status(left, incoming).text_color(rgb(0x1464ce)))
            .child(status(right, outgoing).text_color(rgb(0x1464ce))))
            .child(div().w_full().grid().grid_cols(line.len() as u16)
                .children(line.iter().enumerate().map(|(index, part)| cell(part, start + index, scope))));
    }
    div().w_full().child(body)
}

impl MatchingView
{
    /// @brief 입력 상태가 불완전한 회로는 별도 정의로 보존할 수 있으나 결합 계산을 시작하지 않는다.
    pub(super) fn circuit_blocker(&self) -> Option<String>
    {
        let definition = &self.selected()?["definition"];
        let elements = array(&definition["elements"]);
        if let Some(index) = missing(elements)
        {
            let name = show(&elements[index]["name"]);
            return Some(format!("결합 불가 · {}번 {name} · 연결 소자의 값이 미정입니다.", index + 1));
        }
        if definition["input_reference_plane"].is_null() || definition["load_reference_plane"].is_null()
        {
            return Some("결합 불가 · 입력 기준면과 안테나 부하 기준면을 모두 지정하십시오.".into());
        }
        None
    }

    /// @brief 선택된 원본 회로와 고정 부하의 범위를 표시하고 새 정의를 원본과 구분한다.
    pub(super) fn setup_properties(&self) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2().p_2().min_w_0()
            .child(status("matching-model", "이상 RLC · 전자기 해석 영역 외부".to_owned()))
            .child(status("matching-model-limits", "부품 손실·공차는 미지정입니다. 회로 응답과 방사 결과를 구분합니다.".to_owned()))
            .child(status("matching-antenna", format!("안테나 입력 · {}", self.coupling.load_name().unwrap_or("선택 전"))));
        let original = self.selected().filter(|record| self.draft.as_ref().is_none_or(|draft| draft.copied_from(record)));
        if let Some(draft) = &self.draft
        {
            panel = panel.child(status("matching-preserve", "새 정의 작성 중 · 저장 회로와 과거 결과를 유지합니다.".into()))
                .child(status("matching-draft-count", format!("작성 중인 소자 {}개", draft.element_count())))
                .when(original.is_none(), |panel|
                {
                    panel.child(status("matching-origin-new", "빈 회로에서 시작".into()))
                });
        }
        if let Some(record) = original
        {
            let def = &record["definition"];
            panel = panel.child(status("matching-original-name", format!("선택한 원본 · {}", show(&record["name"]))))
                .child(status("matching-original-id", format!("회로 ID · {}", show(&record["id"]))))
                .child(status("matching-original-count", format!("원본 소자 {}개", array(&def["elements"]).len())))
                .children(array(&def["assumptions"]).iter().enumerate().map(|(index, value)|
                {
                    status(format!("matching-assumption-{index}"), format!("원래 가정 · {}", show(value)))
                }));
        }
        panel.child(status("matching-switch-legend", "미실장과 개방은 열린 경로로 계산하고 단락은 도선으로 계산합니다.".to_owned()))
    }
}
