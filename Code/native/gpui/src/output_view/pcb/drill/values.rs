//! @brief 가공 공구와 완성 치수를 구분하고 기판 원점 기준 XNC의 실제 좌표를 읽는다.

use super::{Value, cam::mm};

/// @brief 도금 상태가 명시되지 않은 행을 비도금으로 간주하지 않는다.
pub(super) fn plating(row: &Value) -> &'static str
{
    match row["plating"].as_str()
    {
        Some("plated") => "도금 PTH",
        Some("unplated") => "비도금 NPTH",
        _ => "도금 미정",
    }
}

/// @brief 원본 도금 두께만 읽고 비도금과 두께 미정을 구분한다.
pub(super) fn wall(row: &Value) -> String
{
    let value = if row["plating"] == "unplated"
    {
        "비도금".to_owned()
    }
    else
    {
        mm(&row["plating_thickness_mm"])
    };
    format!("원본 도금 두께 {value}")
}

/// @brief 슬롯의 완성 폭과 양 끝을 포함한 전체 길이를 각각 보존한다.
pub(super) fn finished(row: &Value) -> String
{
    if row["kind"] == "capsule"
    {
        format!("폭 {}, 전체 길이 {}", mm(&row["finished_width_mm"]), mm(&row["finished_length_mm"]))
    }
    else
    {
        format!("완성 지름 {}", mm(&row["finished_diameter_mm"]))
    }
}

/// @brief 공구와 완성 치수를 값과 단위가 함께 이동하는 항목으로 나눈다.
pub(super) fn dimensions(row: &Value) -> Vec<String>
{
    let tool = mm(&row["tool_diameter_mm"]);
    if row["kind"] == "capsule"
    {
        let width = mm(&row["finished_width_mm"]);
        let length = mm(&row["finished_length_mm"]);
        vec![format!("공구 {tool}"), format!("폭 {width}"), format!("길이 {length}")]
    }
    else
    {
        let diameter = mm(&row["finished_diameter_mm"]);
        vec![format!("공구 {tool}"), format!("지름 {diameter}")]
    }
}

/// @brief 실제 출력기가 파일을 확정한 객체에만 경로와 파일 역할을 표시한다.
pub(super) fn destination(row: &Value) -> String
{
    let output = &row["output"];
    let Some(file) = output["file"].as_str() else
    {
        return "생성 파일 미확정".to_owned();
    };
    let function = output["function"].as_str().unwrap_or("역할 미정");
    let width = mm(&output["finished_width_mm"]);
    format!("{file} · {function} · XNC 치수 {width}")
}

/// @brief 시안 51의 기존 접근성 이름을 유지하면서 선택한 드릴의 상태를 읽는다.
pub(super) fn description(row: &Value) -> String
{
    let name = row["name"].as_str().unwrap_or("홀");
    let wall = if row["plating"] == "plated"
    {
        format!(" · 도금 두께 {}", mm(&row["plating_thickness_mm"]))
    }
    else
    {
        String::new()
    };
    format!("{name} · {} · 공구 {} · {}{wall} · {}",
        plating(row), mm(&row["tool_diameter_mm"]), finished(row), destination(row))
}

/// @brief 원본 비아의 시작과 끝을 유지하고 명시된 도체층만 XNC 번호에 대응시킨다.
pub(super) fn span(row: &Value) -> String
{
    let scope = &row["span"];
    let (Some(start), Some(end), Some(count), Some(through)) = (
        scope["start"]["number"].as_u64(), scope["end"]["number"].as_u64(),
        scope["conductor_count"].as_u64(), scope["through"].as_bool(),
    ) else
    {
        return "관통 범위 미정".to_owned();
    };
    let kind = if through
    {
        "전체 관통"
    }
    else
    {
        "부분 관통"
    };
    let first = scope["start"]["name"].as_str().unwrap_or("이름 미정");
    let last = scope["end"]["name"].as_str().unwrap_or("이름 미정");
    format!("{kind} · L{start} {first} → L{end} {last} · 도체 {count}층")
}

/// @brief 원본에서 값을 추정하지 않고 정수 격자에서 얻은 XNC의 절대 mm 좌표를 표시한다.
pub(super) fn path(row: &Value) -> String
{
    let path = &row["output"]["path"];
    let point = |field: &str|
    {
        let values = &path[field];
        let (x, y) = values[0].as_f64().zip(values[1].as_f64())?;
        Some(format!("X{x:.6} Y{y:.6}"))
    };
    if let Some((start, end)) = point("start_mm").zip(point("end_mm"))
    {
        return format!("슬롯 중심 경로 · G00 {start} → G01 {end} mm");
    }
    if let Some(center) = point("center_mm")
    {
        return format!("중심 · {center} mm");
    }
    // 부분 관통을 선택하면 위쪽 문제 목록을 벗어나도 출력 차단 사유를 함께 읽을 수 있다.
    if row["span"]["through"] == false && !row["output"]["file"].is_string()
    {
        return "XNC 좌표 미확정 · 부분 관통에는 층별 XNC 드릴 파일이 필요합니다.".to_owned();
    }
    "XNC 좌표 미확정".to_owned()
}

/// @brief 공구가 미정이어도 완성 치수와 출력 여부는 별도 항목으로 남긴다.
pub(super) fn check(row: &Value) -> &'static str
{
    if row["span"]["through"] == false
    {
        "부분 관통"
    }
    else if !row["output"]["file"].is_string()
    {
        "파일 미확정"
    }
    else if !row["tool_diameter_mm"].is_number()
    {
        "공구 미정"
    }
    else if row["kind"] == "capsule"
    {
        "직선 슬롯"
    }
    else
    {
        "원형 홀"
    }
}
