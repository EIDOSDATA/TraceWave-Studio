//! @brief 코어의 SI 단면 검토를 층 식별도와 두께·Z 범위 대조표로 표시한다.

use super::model::{Source, rows};
use crate::workspace::{label, section_title};
use gpui::{Div, Role, div, prelude::*, rgb};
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
fn interval(lower: &Value, upper: &Value) -> String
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
fn strip(row: &Value, surface: bool) -> Div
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
    div().w_full().p_2().bg(rgb(color)).child(label(format!("stack-strip-{id}"), text))
}

/// @brief 저장된 기본 층은 낮은 Z부터 기록돼 있어 위에서 아래로 볼 때 역순으로 나열한다.
pub(super) fn diagram(report: &Value) -> Div
{
    let stack = &report["stack_review"];
    let surfaces = rows(&stack["surfaces"]);
    let layers = rows(&stack["rows"]);
    let surface = |side: &'static str|
    {
        surfaces.iter().filter(move |row| row["side"] == side).map(|row| strip(row, true))
    };
    div().w_full().flex().flex_col().gap_2()
        .child(section_title("기판 단면"))
        .child(label("stack-diagram-caption", "층 식별용 도식 · 두께 단위 mm".to_owned()))
        .child(div().w_full().flex().flex_col().gap_1()
            .children(surface("top"))
            .children(layers.iter().rev().map(|row| strip(row, false)))
            .when(layers.is_empty(), |panel| panel.child(label("stack-no-layers", "기본 층이 없습니다.".to_owned())))
            .children(surface("bottom")))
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

/// @brief 저장한 층명, 재료와 단면을 코어가 제공한 순서와 단위로 대조한다.
pub(super) fn table(source: &Source) -> Div
{
    let stack = &source.report["stack_review"];
    let layers = rows(&stack["rows"]);
    let surfaces = rows(&stack["surfaces"]);
    let mut table = div().id("stack-layer-table").accessibility_id("stack-layer-table")
        .role(Role::Table).aria_label("기본 적층의 두께와 Z 범위 (mm)")
        .aria_row_count(layers.len() + 1).aria_column_count(4)
        .w_full().flex().flex_col()
        .child(row("header", ["층", "재료", "두께", "Z 범위"].map(str::to_owned), true));
    for (index, layer) in layers.iter().enumerate()
    {
        let material = layer["material_id"].as_str()
            .and_then(|id| source.materials.get(id)).map(String::as_str).unwrap_or("미정");
        let cells = [
            layer["name"].as_str().unwrap_or("미정").to_owned(),
            material.to_owned(),
            millimeters(&layer["thickness"]),
            interval(&layer["z_min"], &layer["z_max"]),
        ];
        table = table.child(row(&index.to_string(), cells, false));
    }
    div().w_full().flex().flex_col().gap_2()
        .child(section_title("구성 층 (mm)"))
        .child(table)
        .children(surfaces.iter().enumerate().map(|(index, layer)|
        {
            let name = layer["name"].as_str().unwrap_or("미정");
            let limits = &layer["interval_si"];
            let range = interval(&limits[0], &limits[1]);
            label(format!("stack-surface-{index}"), format!("표면층 {name} · Z {range}"))
        }))
}

/// @brief 표의 너비가 좁아져도 접근성 트리에 각 셀의 전체 텍스트가 남는다.
fn row(key: &str, cells: [String; 4], header: bool) -> gpui::Stateful<Div>
{
    let role = if header
    {
        Role::ColumnHeader
    }
    else
    {
        Role::Cell
    };
    div().id(format!("stack-row-{key}")).role(Role::Row).aria_label(cells.join(" · "))
        .w_full().flex().items_start().gap_1().p_1().border_b_1().border_color(rgb(0xd0d8e3))
        .when(header, |row| row.bg(rgb(0xe8eff7)))
        .children(cells.into_iter().enumerate().map(|(column, value)|
        {
            label(format!("stack-cell-{key}-{column}"), value.clone()).role(role).aria_label(value)
                .flex_1().min_w_0()
        }))
}
