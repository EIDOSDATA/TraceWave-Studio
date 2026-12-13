//! @brief 검사 원문의 행, 입력 경로와 검사 당시 이름을 한 보고서 안에서만 연결한다.

use super::{Coordinate, Input, PAGE, ParameterField, RULE_INCLUSIONS, RuleInputs, Uuid, Value, rows, text, uuid};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

/// @brief 범위를 바꾸거나 새 개정을 검사하면 이전 버튼의 동작을 무시한다.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RowKey
{
    report: String,
    row: String,
}

/// @brief 선택한 보고서와 같은 개정의 편집 경로만 한 쌍으로 빌린다.
pub(super) struct Entry<'a>
{
    pub(super) id: &'a str,
    pub(super) report: &'a Value,
    pub(super) inputs: &'a RuleInputs,
    pub(super) scope: usize,
}

/// @brief 표시할 수 있는 실제 행 수는 코어가 집계한 전체 검사 수와 다를 수 있다.
pub(super) struct Page<'a>
{
    pub(super) start: usize,
    pub(super) count: usize,
    pub(super) rows: Vec<&'a Value>,
    pub(super) selected: &'a Value,
}

impl<'a> Entry<'a>
{
    /// @brief 현재 작업과 저장본이 모두 검사 개정과 같을 때만 편집·이동을 허용한다.
    pub(super) fn current(&self, saved: Uuid, head: Uuid) -> Option<Uuid>
    {
        uuid(&self.report["revision_id"]).filter(|id| *id == saved && saved == head)
    }

    /// @brief 같은 행 ID를 가진 두 보고서도 원문 해시로 구분한다.
    pub(super) fn key(&self, row: &Value) -> RowKey
    {
        RowKey { report: self.id.to_owned(), row: text(&row["id"]).to_owned() }
    }

    /// @brief 현재 페이지에서 선택된 행과 요청의 원문 해시를 모두 확인한다.
    pub(super) fn matches(&self, row: &Value, key: &RowKey) -> bool
    {
        self.id == key.report && row["id"] == key.row
    }

    /// @brief 이전 곳에 있던 선택은 새 페이지의 첫 행으로 복원한다.
    pub(super) fn page(&self, all: bool, offset: usize, selected: Option<&str>) -> Option<Page<'a>>
    {
        let checks = report_rows(self.report, all);
        let count = checks.len();
        let start = offset.min(count.checked_sub(1)?) / PAGE * PAGE;
        let rows = checks.into_iter().skip(start).take(PAGE).collect::<Vec<_>>();
        let selected = rows.iter().find(|row| row["id"].as_str() == selected).copied().unwrap_or(rows[0]);
        Some(Page { start, count, rows, selected })
    }
}

/// @brief 검사 행이 명시한 규칙 ID와 객체를 해당 편집 입력으로 연결한다.
pub(super) fn related_input(row: &Value, entry: &Entry) -> Option<Input>
{
    if let Some(input) = entry.inputs.get(text(&row["id"]))
    {
        return Some(Input::Quantity(*input));
    }
    let field = match text(&row["rule"])
    {
        "parameter_minimum" => ParameterField::Minimum,
        "parameter_maximum" => ParameterField::Maximum,
        "parameter_integer" => ParameterField::Integer,
        "expected_connected" | "expected_isolated" | "expected_parasitic" =>
        {
            return uuid(&row["details"]["connection_id"]).map(Input::Connection);
        }
        _ => return None,
    };
    let [target, parameter] = rows(&row["object_ids"]) else
    {
        return None;
    };
    Some(Input::Parameter { target: uuid(target)?, parameter: uuid(parameter)?, field })
}

/// @brief 잘린 검사 표와 문제 목록이 공유하는 행은 한 번만 표시한다.
fn report_rows(report: &Value, include_passed: bool) -> Vec<&Value>
{
    let mut seen = BTreeSet::new();
    let mut entries = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter(|row|
    {
        (include_passed || matches!(row["status"].as_str(), Some("failed" | "not_evaluated")))
            && row["id"].as_str().is_some_and(|id| seen.insert(id))
    }).collect::<Vec<_>>();
    entries.sort_by_key(|row| match row["status"].as_str()
    {
        Some("failed") => 0,
        Some("not_evaluated") => 1,
        Some("passed") => 2,
        _ => 3,
    });
    entries
}

/// @brief 판정이 생략된 경우 미평가로 단정하지 않는다.
pub(super) fn verdict(row: &Value) -> &'static str
{
    match row["status"].as_str()
    {
        Some("passed") => "만족",
        Some("failed") => "위반",
        Some("not_evaluated") => "미평가",
        Some("not_applicable") => "적용 안 함",
        _ => "미기록",
    }
}

/// @brief 규칙의 식별자를 화면에서 쓰는 용어로 바꾼다.
pub(super) fn rule_name(key: &str) -> &str
{
    match key
    {
        "geometry_coverage" => "도체 치수",
        "board_containment" => "기판 경계",
        "board_width_max" => "기판 X 최대 크기",
        "board_height_max" => "기판 Y 최대 크기",
        "board_diameter_max" => "원형 기판 최대 지름",
        "board_thickness_max" => "적층 전체 최대 두께",
        "parameter_minimum" => "매개변수 하한",
        "parameter_maximum" => "매개변수 상한",
        "parameter_integer" => "매개변수 정수 조건",
        "expected_connected" => "기대 연결",
        "expected_isolated" => "기대 분리",
        "expected_parasitic" => "기생 도체 분리",
        "different_net_short" => "다른 net의 접촉",
        "net_contact" | "contact_uncertain" => "도체 접촉",
        "minimum_width" => "최소 도체 폭",
        "minimum_clearance" => "다른 net의 최소 간격",
        "minimum_edge_clearance" => "최소 기판 외곽 거리",
        "minimum_tool_hole" => "최소 공구 드릴 지름",
        "minimum_annular_ring" => "최소 환형 링",
        "maximum_via_aspect_ratio" => "최대 비아 종횡비",
        "via_tool_relation" => "공구와 완성 홀·도금 관계",
        "manufacturing_coverage" => "치수 미정·미지원 도체",
        "manufacturing_profile" => "제조 규칙 지정",
        _ => key,
    }
}

/// @brief 검사 당시의 객체 이름이 없으면 원래 ID를 보인다.
pub(super) fn subject(row: &Value, report: &Value) -> String
{
    let names = rows(&row["object_ids"]).iter().filter_map(|id|
    {
        let id = id.as_str()?;
        Some(report["object_labels"][id].as_str().unwrap_or(id))
    }).collect::<Vec<_>>();
    if names.is_empty()
    {
        "공통 입력".to_owned()
    }
    else
    {
        names.join(" / ")
    }
}

/// @brief 해당 검사에 기록된 도체만 위치 이동 후보로 제공한다.
pub(super) fn conductors<'a>(row: &'a Value, report: &'a Value) -> impl Iterator<Item = (Uuid, &'a str)> + 'a
{
    rows(&row["object_ids"]).iter().filter_map(|raw|
    {
        Some((uuid(raw)?, report["conductor_labels"][raw.as_str()?].as_str()?))
    })
}

/// @brief 코어가 실제 계산한 유한한 검사 좌표만 2D 표시로 전달한다.
pub(in crate::workspace::target_band) fn check_location(row: &Value) -> Option<Coordinate>
{
    let [x, y] = rows(&row["location_mm"]) else
    {
        return None;
    };
    let point = [x.as_f64()?, y.as_f64()?];
    point.iter().all(|value| value.is_finite()).then_some(point)
}

/// @brief 선택 기준과 원래 수치·출처·대상을 함께 복사한다.
pub(super) fn copy_text(row: &Value, entry: &Entry) -> String
{
    let report = &entry.report;
    let status = verdict(row);
    let rule = rule_name(text(&row["rule"]));
    let scope = RULE_INCLUSIONS[entry.scope].1;
    let names = subject(row, report);
    let unit = row["unit"].as_str().filter(|unit| *unit != "1").unwrap_or_default();
    let mut lines = vec![
        format!("검사 개정 {}", text(&report["revision_id"])),
        format!("개정 SHA-256 {}", text(&report["revision_hash"])),
        format!("검사 범위 {scope}"),
        format!("보고서 SHA-256 {}", entry.id),
        format!("검사 행 ID {}", text(&row["id"])),
        format!("{status} · {rule} · {names}"),
        text(&row["message"]).to_owned(),
    ];
    if !row["measured"].is_null() || !row["limit"].is_null()
    {
        let exact = |key|
        {
            if row[key].is_null()
            {
                "미정".to_owned()
            }
            else
            {
                format!("{} {unit}", row[key]).trim_end().to_owned()
            }
        };
        lines.push(format!("측정값 {} · 한계 {}", exact("measured"), exact("limit")));
    }
    if let Some([x, y]) = check_location(row)
    {
        lines.push(format!("검사 위치 · X {x} mm · Y {y} mm"));
    }
    for id in rows(&report["scope"]["target_ids"]).iter().filter_map(Value::as_str)
    {
        lines.push(format!("검사 목표 ID {id}"));
    }
    for (key, title) in [("object_ids", "대상 ID"), ("field_paths", "입력 경로"), ("source_refs", "출처")]
    {
        lines.extend(rows(&row[key]).iter().filter_map(Value::as_str).map(|value| format!("{title} {value}")));
    }
    lines.join("\n")
}

/// @brief 표시용 반올림이나 번역을 적용하지 않은 선택 행을 코어 저장 형식으로 복사한다.
pub(super) fn original(row: &Value) -> tracewave_core::Result<String>
{
    String::from_utf8(tracewave_core::canonical_bytes(row)?)
        .map_err(|_| tracewave_core::Error::Integrity("검사 행의 UTF-8 원문을 읽을 수 없습니다."))
}
