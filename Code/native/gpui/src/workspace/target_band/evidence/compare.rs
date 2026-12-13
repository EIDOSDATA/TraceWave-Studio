//! @brief 명령을 다시 적용하지 않고 실제 전후 개정에서 같은 목표의 입력값만 대조한다.

use super::{Error, Project, Result, Uuid, Value, json, rows, source_status, text, uuid};

pub(super) struct Difference
{
    pub(super) id: &'static str,
    pub(super) title: &'static str,
    pub(super) before: String,
    pub(super) after: String,
    pub(super) changed: bool,
}

/// @brief 이름이나 목록 순번이 같은 다른 목표를 선택하지 않는다.
pub(super) fn target(document: &Value, id: Uuid) -> Option<&Value>
{
    rows(&document["targets"]).iter().find(|item| uuid(&item["id"]) == Some(id))
}

/// @brief 목표가 없던 개정과 명시적으로 미정인 입력을 구분한다.
fn display(item: Option<&Value>, key: &str) -> String
{
    let Some(item) = item else
    {
        return "목표 없음".to_owned();
    };
    let value = item.pointer(key).unwrap_or(&Value::Null);
    match key
    {
        "/band/start" | "/band/end" | "/band/reference" | "/reference_impedance" =>
        {
            let Some(number) = value["value_si"].as_f64() else
            {
                return "미정".to_owned();
            };
            let (scale, unit) = match value["display_unit"].as_str()
            {
                Some("GHz") => (1e9, "GHz"),
                Some("MHz") => (1e6, "MHz"),
                Some("kHz") => (1e3, "kHz"),
                _ if key == "/reference_impedance" => (1., "Ω"),
                _ => (1., "Hz"),
            };
            format!("{} {unit} · {}", number / scale, source_status(text(&value["status"])))
        }
        "/criteria" =>
        {
            if rows(value).is_empty()
            {
                return "기준 없음".to_owned();
            }
            rows(value).iter().map(|row|
            {
                let limit = &row["limit"];
                let threshold = limit["value"].as_f64().map_or_else(|| "미정".to_owned(), |value| value.to_string());
                let operator = match row["operator"].as_str()
                {
                    Some("le") => "≤",
                    Some("ge") => "≥",
                    _ => "미정",
                };
                format!("{} {operator} {threshold} {}", text(&row["metric"]), text(&limit["unit"]))
            }).collect::<Vec<_>>().join("\n")
        }
        "/band/sampling" if value["kind"] == "explicit" =>
        {
            let items = rows(&value["frequencies"]);
            let preview = items.iter().take(5).map(|point|
            {
                point["value_si"].as_f64().map_or_else(|| "미정".to_owned(), |hz| format!("{hz} Hz"))
            }).collect::<Vec<_>>().join(" · ");
            if items.len() > 5
            {
                return format!("명시 {}개 중 첫 5개 · {preview}", items.len());
            }
            format!("명시 {}개 · {preview}", items.len())
        }
        "/band/sampling" if value["kind"] == "linear" => format!("등간격 {}개", value["count"]),
        "/source_refs" => rows(value).iter().map(text).collect::<Vec<_>>().join("\n"),
        _ if value.is_object() || value.is_array() => value.to_string(),
        _ => text(value).to_owned(),
    }
}

/// @brief 표시가 같아도 단위나 출처·사용자 상태가 다른 원래 수량을 변경으로 표시한다.
pub(super) fn differences(before: Option<&Value>, after: Option<&Value>) -> Vec<Difference>
{
    let mut result = Vec::new();
    for (id, title, key) in [
        ("name", "목표 이름", "/name"),
        ("start", "대역 시작", "/band/start"),
        ("end", "대역 끝", "/band/end"),
        ("reference", "기준 주파수", "/band/reference"),
        ("sampling", "표본", "/band/sampling"),
        ("criteria", "성능 기준", "/criteria"),
        ("port", "평가 포트", "/port_id"),
        ("plane", "기준면", "/reference_plane"),
        ("impedance", "기준 임피던스", "/reference_impedance"),
        ("observation", "관측 조건", "/observation"),
        ("constraints", "목표 제약", "/constraints"),
        ("origin", "출처와 변경 사유", "/source_refs"),
    ]
    {
        let changed = before.and_then(|item| item.pointer(key)) != after.and_then(|item| item.pointer(key));
        if changed || matches!(id, "name" | "start" | "end" | "criteria")
        {
            result.push(Difference
            {
                id, title, before: display(before, key), after: display(after, key), changed,
            });
        }
    }
    result
}

/// @brief 이력 한 건의 부모·자식 개정과 목표 ID가 모두 일치해야 수치를 나란히 표시한다.
pub(super) fn read(project: &Project, report: &Value, id: Uuid, index: usize) -> Result<Vec<Difference>>
{
    let Some(row) = rows(&report["history"]).get(index) else
    {
        return Ok(Vec::new());
    };
    let first = uuid(&row[0]).ok_or(Error::Integrity("이전 개정 식별자가 없습니다."))?;
    let second = uuid(&row[1]).ok_or(Error::Integrity("변경 개정 식별자가 없습니다."))?;
    let left = project.read_revision(first)?;
    let right = project.read_revision(second)?;
    let before = target(&left, id);
    let after = target(&right, id);
    if !rows(&right["parent_revision_ids"]).contains(&json!(first))
        || (before.is_none() && after.is_none())
    {
        return Err(Error::Integrity("선택한 명령의 전후 개정 또는 목표가 일치하지 않습니다."));
    }
    Ok(differences(before, after))
}
