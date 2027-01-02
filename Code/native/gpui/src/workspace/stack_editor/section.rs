//! @brief 코어의 SI 단면 검토를 층 식별도와 두께·Z 범위 대조표로 표시한다.

use super::model::rows;
use super::selection::{Comparison, Place};
use super::{StackEditor, Workspace};
use crate::workspace::{label, section_title};
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief mm 단위로 표시한다. 미정과 실제 영을 구분하고 작은 차이를 영으로 반올림하지 않는다.
pub(in crate::workspace) fn millimeters(value: &Value) -> String
{
    let Some(number) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let mm = number * 1_000.0;
    if !mm.is_finite()
    {
        return "표시 범위 초과".to_owned();
    }
    if mm == 0.0
    {
        return "0".to_owned();
    }
    if !(0.000_001..1.0e9).contains(&mm.abs())
    {
        return format!("{mm:.8e}");
    }
    format!("{mm:.9}").trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// @brief 두께가 없는 구간도 하한과 상한을 독립적으로 표시한다.
pub(super) fn interval(lower: &Value, upper: &Value) -> String
{
    format!("{} ~ {}", millimeters(lower), millimeters(upper))
}

/// @brief 미정 명목값에 수치 단위를 붙이지 않는다.
pub(super) fn nominal(value: &str) -> String
{
    if value.is_empty()
    {
        return "미정".to_owned();
    }
    format!("{value} mm")
}

/// @brief 단면도의 색과 텍스트로 층 역할을 함께 식별한다.
fn strip(row: &Value, surface: bool, editor: &StackEditor, comparison: &Comparison, cx: &mut Context<Workspace>) -> Div
{
    let name = row["name"].as_str().unwrap_or("이름 미정");
    let (role, color, thickness) = if surface
    {
        let side = match row["side"].as_str()
        {
            Some("top") => "상면",
            Some("bottom") => "하면",
            _ => "외면",
        };
        (side, 0xd8ede7, &row["thickness_si"])
    }
    else
    {
        let (role, color) = match row["role"].as_str()
        {
            Some("conductor") => ("도체", 0xf5dfbc),
            Some("dielectric") => ("유전체", 0xdde8f8),
            Some(other) => (other, 0xe7ebef),
            None => ("역할 미정", 0xe7ebef),
        };
        (role, color, &row["thickness"])
    };
    let id = row["id"].as_str().unwrap_or_default();
    let text = format!("{role} · {name} · {}", millimeters(thickness));
    let description = label(format!("stack-strip-{id}"), text.clone());
    if !surface && let Some(entry) = editor.selection.entry(row)
    {
        let key = entry.id;
        let selected = editor.selection.selected(key);
        let handle = entry.strip.focus.clone();
        let button = div().id(format!("stack-pick-strip-{id}")).accessibility_id(format!("stack-pick-strip-{id}"))
            .role(Role::Button).aria_label(super::table::choice_name(&text, selected)).track_focus(&handle)
            .flex().items_center().justify_between().gap_1().w_full().px_2().py_1()
            .bg(rgb(color)).cursor_pointer().border_2().border_color(rgb(color))
            .hover(|style| style.border_color(rgb(0x42658b)))
            .when(selected, |line| line.border_color(rgb(0x125ba3)))
            .focus(|line| line.border_color(rgb(0x103b64)).underline())
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _|
            {
                // @brief 한글 조합을 확인한 뒤 선택이 허용된 경우에만 초점을 넘긴다.
                window.prevent_default();
            })
            .child(description.min_w_0())
            .when(selected, |line| line.child(div().flex_none().text_size(px(13.)).text_color(rgb(0x15395b)).child("✓ 선택")))
            .on_click(cx.listener(move |view, _, window, cx|
            {
                view.pick_stack_layer(key, &handle, Place::Strip, window, cx);
            }));
        return comparison.track(entry, Place::Strip, button);
    }
    div().w_full().px_2().py_1().bg(rgb(color)).child(description)
}

/// @brief 저장된 기본 층은 낮은 Z부터 기록돼 있어 위에서 아래로 볼 때 역순으로 나열한다.
pub(super) fn diagram(report: &Value, editor: &StackEditor, comparison: &Comparison, cx: &mut Context<Workspace>) -> Div
{
    let stack = &report["stack_review"];
    let surfaces = rows(&stack["surfaces"]);
    let layers = rows(&stack["rows"]);
    let mut bands = div().w_full().flex().flex_col().gap_1();
    for row in surfaces.iter().filter(|row| row["side"] == "top")
    {
        bands = bands.child(strip(row, true, editor, comparison, cx));
    }
    for row in layers.iter().rev()
    {
        bands = bands.child(strip(row, false, editor, comparison, cx));
    }
    if layers.is_empty()
    {
        bands = bands.child(label("stack-no-layers", "기본 층이 없습니다.".to_owned()));
    }
    for row in surfaces.iter().filter(|row| row["side"] == "bottom")
    {
        bands = bands.child(strip(row, true, editor, comparison, cx));
    }
    let title = div().w_full().flex().flex_col().gap_2().child(section_title("기판 단면"));
    let caption = label("stack-diagram-caption", "층 식별용 도식 · 두께 단위 mm".to_owned());
    // 작은 창에서는 단면을 표의 제목 바로 옆에서 시작해 구성 열 이름도 남긴다.
    let diagram = if comparison.together()
    {
        title.child(bands).child(caption)
    }
    else
    {
        title.child(caption).child(bands)
    };
    diagram
        .child(label("stack-z-reference", "기판 원점 기준 Z · 두께 비례 생략".to_owned()))
        .child(label("stack-em-exclusions", format!("해석 제외 {}건", rows(&report["em_status"]).len())))
}

/// @brief 표시 단위가 같은 합계, 외면 간 거리 및 차이를 별도 항목으로 보인다.
pub(super) fn summary(report: &Value) -> Div
{
    let stack = &report["stack_review"];
    let measures = [
        ("stack-base-sum", "기본 층 두께 합계", "base_sum_si"),
        ("stack-base-extent", "기본 적층 Z 범위 길이", "base_extent_si"),
        ("stack-full-extent", "표면층 포함 외면 간 거리", "full_extent_si"),
        ("stack-difference", "선택 범위 길이 − 명목 총두께", "nominal_difference_si"),
    ];
    let gaps = rows(&stack["gaps"]);
    let layers = rows(&stack["rows"]);
    let name = |id: &Value|
    {
        layers.iter().find(|layer| layer["id"] == *id).and_then(|layer| layer["name"].as_str()).unwrap_or("미정")
    };
    div().w_full().flex().flex_col().gap_1()
        .child(section_title("두께 대조 (mm)"))
        .child(label("stack-base-z", format!("기본 적층 Z 범위  {}",
            interval(&stack["base_si"][0], &stack["base_si"][1]))))
        .children(measures.into_iter().map(|(id, title, key)|
        {
            let value = millimeters(&stack[key]);
            label(id, format!("{title}  {value}"))
        }))
        .children(gaps.iter().enumerate().map(|(index, gap)|
        {
            let text = format!("{} ~ {} 사이 간격 {}", name(&gap["from"]), name(&gap["to"]), millimeters(&gap["length_si"]));
            label(format!("stack-gap-{index}"), text).text_color(rgb(0x884715))
        }))
        .child(label("stack-difference-note", "기본 층 두께가 미정이면 합계도 미정입니다. 명목 차이를 각 층에 배분하지 않습니다.".to_owned()))
}
