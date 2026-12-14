//! @brief 원문의 관측과 상충 문구, 생성에 사용한 가정과 아직 확인하지 않은 범위를 구별한다.

use gpui::prelude::*;
use super::super::quantity;
use super::{Div, Value, div, label, rgb, rows, table::{self, Row}, text};

/// @brief 생성 수가 없는 오래된 자료를 실제 0개 생성과 구분한다.
pub(super) fn generated(record: &Value) -> String
{
    let count = |key: &str| record[key].as_u64()
        .map_or_else(|| "미정".to_owned(), |value| format!("{value}개"));
    format!("생성 도체 {} · 생성 포트 {}", count("generated_geometry_count"), count("generated_port_count"))
}

/// @brief 공통 모양만 맞추고 출처의 문구·정밀도와 순서는 그대로 둔다.
fn entry(
    id: impl Into<String>, category: &str, detail: impl Into<String>, status: &str, warning: bool,
) -> Row<3>
{
    Row {
        id: format!("geometry-source-{}", id.into()),
        fields: [category.to_owned(), detail.into(), status.to_owned()],
        warning,
    }
}

/// @brief 초기식을 사용하지 않은 카드는 초기식의 사용자 가정이나 검증 표시를 만들지 않는다.
fn estimate_rows(estimate: &Value, output: &mut Vec<Row<3>>)
{
    if !estimate.is_object()
    {
        return;
    }
    let verified = match estimate["conditions_verified"].as_bool()
    {
        Some(true) => "확인 기록 있음",
        Some(false) => "미검증",
        None => "미정",
    };
    output.push(entry("estimate-recipe", "초기식 범위", text(&estimate["recipe"]["label"]), "원문 범위만 계산", false));
    if let Some(formula) = estimate["recipe"]["formula"].as_str()
    {
        output.push(entry("estimate-formula", "계산식", formula, text(&estimate["recipe"]["equation"]), false));
    }
    if let Some(scope) = estimate["recipe"]["frequency_scope"].as_str()
    {
        output.push(entry("estimate-frequency-scope", "주파수 범위", scope, "초기식 적용 한계", false));
    }
    output.push(entry("estimate-size", "계산값", format!("주파수 {} · 초기 길이 {}",
        quantity(&estimate["frequency"]), quantity(&estimate["length"])), "초기 추정", false));
    output.push(entry("estimate-condition", "확인 기록", format!("채택 당시 조건 확인 · {verified}"),
        "채택 시점 기준", false));
    for (index, item) in rows(&estimate["recipe"]["conditions"]).iter().enumerate()
    {
        output.push(entry(format!("estimate-clause-{index}"), "적용 조건", text(item), "현재 적합성 별도 확인", false));
    }
    output.push(entry("user-assumption", "사용자 가정",
        format!("사용자 가정 · {}", text(&estimate["user_assumption"])), "채택 당시 기록", false));
}

/// @brief 공유 PDF의 서로 다른 카드 및 원호가 포함된 원문 묶음을 모두 봉인된 근거로 판별한다.
pub(super) fn condition_rows(record: &Value) -> Vec<Row<3>>
{
    let source = &record["evidence"];
    let mut output = Vec::new();
    for (index, item) in rows(&source["source_conflicts"]).iter().enumerate()
    {
        output.push(entry(format!("conflict-{index}"), "원문 불일치", text(item), "임의 선택·평균 보류", true));
    }
    for (index, item) in rows(&source["source_reported"]).iter().enumerate()
    {
        output.push(entry(format!("reported-{index}"), "원문 조건", text(item), "현 설계에서 별도 확인", false));
    }
    if let Some(derivation) = source["derivation"].as_str()
    {
        output.push(entry("derivation", "원문 해석", derivation, "부분 기하", false));
    }
    if let Some(step) = source["coordinate_step_mm"].as_f64()
    {
        output.push(entry("coordinate", "좌표 단위", format!("{} · {step} mm", text(&source["coordinate_format"])),
            "원문 좌표 간격", false));
    }
    if let Some(error) = source["endpoint_radius_difference_mm"].as_f64()
    {
        output.push(entry("radius-difference", "끝점 반지름 차이", format!("{error} mm"), "원문 좌표 기준", false));
    }
    estimate_rows(&record["estimate"], &mut output);
    for (index, item) in rows(&record["assumptions"]).iter().enumerate()
    {
        output.push(entry(format!("adoption-{index}"), "채택 가정", text(item), "생성 당시 기준", false));
    }
    output
}

/// @brief 문헌 수치가 없으면 자료 상태를 명시하고 추정값으로 채우지 않는다.
pub(super) fn conditions(record: &Value) -> Div
{
    let data = condition_rows(record);
    if data.is_empty()
    {
        return div().child(label("geometry-assumptions-empty", "원문 조건과 채택 가정 기록 없음".to_owned()));
    }
    table::render("geometry-assumptions-conditions", "생성 당시 가정과 확인 범위",
        ["구분", "원문과 생성 조건", "현재 확인 상태"], data)
}

/// @brief 원문에 없는 수행 결과를 덧붙이지 않고 다음에 검토할 작업만 안내한다.
fn next_step(item: &str) -> &'static str
{
    if item.contains("정합") || item.contains("급전") || item.contains("외함")
    {
        "급전·정합·외부 환경 검토"
    }
    else if item.contains("비아") || item.contains("패드")
    {
        "연결·접지와 비아 확인"
    }
    else if item.contains("보드") || item.contains("적층")
    {
        "기판·적층과 설계 규칙 확인"
    }
    else
    {
        "원문과 대조해 별도 검토"
    }
}

/// @brief 명시적으로 생략한 범위와 자료가 부족한 조건을 합치거나 잘라내지 않는다.
pub(super) fn omission_rows(evidence: &Value) -> Vec<Row<2>>
{
    let mut output = Vec::new();
    for (key, category) in [("omitted", "생략"), ("unknown", "미정")]
    {
        if rows(&evidence[key]).is_empty()
        {
            let status = if evidence[key].is_array()
            {
                "기재 항목 없음"
            }
            else
            {
                "기록 미제공"
            };
            output.push(Row {
                id: format!("geometry-source-{key}-empty"),
                fields: [format!("{category} · {status}"), "원문 범위 확인".to_owned()],
                warning: false,
            });
        }
        for (index, value) in rows(&evidence[key]).iter().enumerate()
        {
            let item = text(value);
            let step = if key == "unknown"
            {
                "자료 확보 후 확인"
            }
            else
            {
                next_step(item)
            };
            output.push(Row {
                id: format!("geometry-source-{key}-{index}"),
                fields: [item.to_owned(), format!("{category} · {step}")],
                warning: false,
            });
        }
    }
    output
}

/// @brief 생략과 미정 항목별 후속 작업을 한 표에서 비교한다.
pub(super) fn omissions(record: &Value) -> Div
{
    table::render("geometry-assumptions-omissions", "생략과 미정 조건", ["원문 항목", "구분과 이후 작업"],
        omission_rows(&record["evidence"]))
}

/// @brief 표를 접어도 채택 기록에 명시한 제한은 항상 보인다.
pub(super) fn limits(record: &Value) -> Div
{
    div().min_w_0().flex().flex_col().gap_1()
        .when(record["evidence"]["whole_board_reproduced"] == false, |panel|
        {
            panel.child(label("geometry-source-partial", "부분 기하만 생성 · 전체 기판 미복원".to_owned())
                .text_color(rgb(0x865100)))
        })
        .children(rows(&record["limitations"]).iter().enumerate().map(|(index, item)|
        {
            label(format!("geometry-source-scope-{index}"), text(item).to_owned())
        }))
}
