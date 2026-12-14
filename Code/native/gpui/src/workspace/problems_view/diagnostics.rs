//! @brief 진단의 원문과 검사 당시의 도체 이름, 입력 경로 및 검사점을 읽는다.

use super::*;

/// @brief 진단이 직접 가리키는 경우에만 편집 입력을 제공한다.
pub(super) fn problem_input(row: &Value, document: &Value) -> Option<ProblemInput>
{
    if let Some(input) = geometry_input(row, document)
    {
        return Some(ProblemInput::Geometry(input));
    }
    row["field_paths"].as_array()?.iter().filter_map(Value::as_str)
        .find_map(|path| DesktopRuleInput::from_path(document, path)).map(ProblemInput::Rule)
}

/// @brief 검사 경로를 현재 문서의 직접 입력 수량과 대조한다.
pub(super) fn geometry_input(row: &Value, document: &Value) -> Option<GeometryInput>
{
    row["field_paths"].as_array()?.iter().filter_map(Value::as_str).find_map(|path|
    {
        let (owner, field) = path.strip_prefix("geometry.")?.split_once('.')?;
        let geometry = Uuid::parse_str(owner).ok()?;
        let shape = document["geometry"].as_array()?.iter().find(|shape| shape["id"] == owner)?;
        let path = field.replace('[', ".").replace(']', "");
        let key = format!("{path}.value");
        if !has_geometry_input(&key)
        {
            return None;
        }
        let value = path.split('.').try_fold(shape, |value, segment| match segment.parse::<usize>()
        {
            Ok(index) => value.get(index),
            Err(_) => value.get(segment),
        })?;
        value.get("value_si")?;
        Some(GeometryInput { geometry, field: key })
    })
}

/// @brief 검사 당시 도체로 확인된 대상만 식별자와 이름의 원래 순서로 반환한다.
pub(super) fn conductors<'a>(row: &'a Value, report: &'a Value) -> impl Iterator<Item = (Uuid, &'a str)> + 'a
{
    row["entity_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|id|
    {
        Some((Uuid::parse_str(id).ok()?, report["conductor_labels"][id].as_str()?))
    })
}


/// @brief 좌표가 없거나 쌍이 맞지 않으면 임의로 도체 중심이나 원점을 만들지 않는다.
pub(super) fn location(row: &Value) -> Option<Coordinate>
{
    let [x, y] = row["details"]["location_mm"].as_array()?.as_slice() else
    {
        return None;
    };
    let point = [x.as_f64()?, y.as_f64()?];
    point.iter().all(|value| value.is_finite()).then_some(point)
}

/// @brief 차단 입력의 수와 실제로 평가할 수 없었던 규칙 수를 표시한다.
pub(super) fn problem_counts(report: &Value) -> String
{
    let blocked = report["blocking_count"].as_u64().unwrap_or_default();
    report["not_evaluated_count"].as_u64().map_or_else(|| format!("차단 {blocked}건 · 미평가 집계 없음"),
        |pending| format!("차단 {blocked}건 · 미평가 {pending}건"))
}

/// @brief 원래 규칙에서 실제로 판정한 진단 등급이다.
pub(super) fn severity(row: &Value) -> &'static str
{
    match row["severity"].as_str()
    {
        Some("blocking") => "차단",
        Some("warning") if row["details"]["status"] == "not_evaluated" => "미평가",
        Some("warning") => "경고",
        _ => "진단",
    }
}

/// @brief 원문이 누락된 진단은 사유를 추측하지 않는다.
pub(super) fn message(row: &Value) -> &str
{
    row["message_ko"].as_str().map(crate::core_display::message).unwrap_or("진단 내용이 기록되지 않았습니다.")
}

/// @brief 별도 규칙이 없으면 검사한 입력 경로의 마지막 항목을 사용한다.
fn diagnostic_key(row: &Value) -> Option<&str>
{
    row["details"]["rule"].as_str().or_else(|| row["field_paths"][0].as_str()
        .and_then(|field| field.rsplit('.').next()))
}

/// @brief 원래 진단 등급과 코드, 설명을 접근성 이름에 함께 제공한다.
pub(super) fn diagnostic_title(row: &Value) -> String
{
    let severity = severity(row);
    let code = row["code"].as_str().unwrap_or("미기록");
    let message = message(row);
    let rule = diagnostic_key(row);
    rule.map_or_else(|| format!("{severity} · {code} · {message}"),
        |rule| format!("{severity} · {code} · {rule} · {message}"))
}

/// @brief 개정이 바뀌어도 진단 대상은 검사 당시 도체 이름으로 표시한다.
pub(super) fn problem_subject(row: &Value, report: &Value) -> String
{
    let names = conductors(row, report).map(|(_, name)| name).collect::<Vec<_>>();
    if names.is_empty()
    {
        diagnostic_key(row).map(super::super::rule_names::rule_name).unwrap_or("공통 입력").to_owned()
    }
    else
    {
        names.join(" · ")
    }
}

/// @brief 원래 검사에 단위와 실제 측정값·한계가 기록된 경우만 표시한다.
pub(super) fn limit_values(row: &Value) -> Option<String>
{
    let details = &row["details"];
    let measured = details["measured"].as_f64()?;
    let limit = details["limit"].as_f64()?;
    let unit = details["unit"].as_str()?;
    Some(format!("측정 {measured} {unit} · 한계 {limit} {unit}"))
}
