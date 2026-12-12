//! @brief 과거 결과의 원래 개정과 비교 조건을 보고한다.

use serde_json::{Value, json};
use std::collections::BTreeSet;

mod references;

pub(super) struct ComparisonSource<'a>
{
    pub document: &'a Value,
    pub dataset: &'a Value,
    pub revision: &'a Value,
}

#[derive(Default)]
struct ConditionDisplay
{
    affects_math: bool,
    unit: Option<&'static str>,
    shown: Option<[String; 2]>,
}

pub(super) fn condition_differences([left, right]: [ComparisonSource<'_>; 2]) -> Vec<Value>
{
    let unknown = &Value::Null;
    let display_revision = |revision: &Value| format!("{} ({})", revision["name"].as_str().unwrap_or_default(),
        revision["modified_at"].as_str().unwrap_or_default());
    let mut rows = vec![
        condition("source_revision", "입력 개정", [&left.revision["label"], &right.revision["label"]], &ConditionDisplay {
            shown:Some([display_revision(left.revision), display_revision(right.revision)]), ..Default::default()
        }),
        condition("numerical.termination", "보존된 해석 종료 상태", [unknown, unknown], &ConditionDisplay::default()),
        condition("numerical.formal_convergence", "독립 수렴 검증", [unknown, unknown], &ConditionDisplay::default()),
    ];
    let affects_math = ConditionDisplay {affects_math:true, ..Default::default()};
    for (field, label) in [("wave_definition", "파 정의"), ("phasor_convention", "위상 규약"), ("reference_planes", "기준면"),
        ("port_modes", "포트 모드"), ("current_orientation", "전류 방향")]
    {
        rows.push(condition(field, label, [known(&left.dataset[field]), known(&right.dataset[field])], &affects_math));
    }
    let impedance = [&left.dataset["z0_ohm"], &right.dataset["z0_ohm"]].map(references::known_impedance);
    rows.push(condition("z0_ohm", "기준 임피던스", impedance, &ConditionDisplay {
        affects_math:true, unit:Some("ohm"), shown:Some(impedance.map(impedance_display)),
    }));
    for (field, label) in [("geometry", "기하 원본"), ("materials", "재료 원본"), ("parameters", "설계 변수 원본")]
    {
        rows.push(condition(&format!("design.{field}"), label, [&left.document[field], &right.document[field]], &ConditionDisplay::default()));
    }
    let selection = json!([]);
    rows.push(condition("selection_values", "선택 후보 변수", [&selection, &selection], &ConditionDisplay::default()));
    let mut names = BTreeSet::from(["manufacturing", "measurement"]);
    for source in [&left.dataset["conditions"], &right.dataset["conditions"]]
    {
        if let Some(conditions) = source.as_object()
        {
            names.extend(conditions.keys().map(String::as_str));
        }
    }
    for name in names
    {
        let default;
        let label = match name
        {
            "manufacturing" | "fabrication" => "제작 조건",
            "measurement" => "측정 조건",
            "calibration" => "교정 조건",
            "environment" => "외부 환경",
            "uncertainty" => "불확도",
            "absolute_power_w" => "절대 입력 전력",
            "power_normalization" => "전력 정규화",
            _ =>
            {
                default = format!("조건: {name}");
                &default
            }
        };
        rows.push(condition(&format!("conditions.{name}"), label,
            [&left.dataset["conditions"][name], &right.dataset["conditions"][name]], &ConditionDisplay::default()));
    }
    rows
}

fn condition(field: &str, label: &str, values: [&Value; 2], options: &ConditionDisplay) -> Value
{
    let [left, right] = values;
    let (state, reason) = match (left.is_null(), right.is_null())
    {
        (true, true) => ("both_unknown", "두 자료 모두 해당 조건이 미정입니다."),
        (true, false) | (false, true) => ("one_unknown", "한쪽 조건이 미정입니다."),
        _ if !equivalent(left, right) => ("different", "기록된 조건이 다릅니다. 비교 목적과 적용 범위를 확인하세요."),
        _ if references::has_unresolved_reference(field, left) =>
            ("both_unknown", "두 자료 모두 일부 포트 또는 주파수의 기준이 미정이므로 전체 일치를 판단할 수 없습니다."),
        _ => ("equal", "기록된 조건이 같습니다. 물리 검증 완료를 뜻하지 않습니다."),
    };
    let shown = options.shown.clone().unwrap_or_else(|| values.map(|value| display(value, 0)));
    let state_for = |value: &Value| if value.is_null() {"missing"} else {"recorded"};
    json!({"field":field,"label":label,"left_display":shown[0],"right_display":shown[1],
        "left_state":state_for(left),"right_state":state_for(right),"unit":options.unit,
        "difference":state,"affects_math":options.affects_math,"reason":reason})
}

fn known(value: &Value) -> &Value
{
    if value == "unknown" || value.as_array().is_some_and(|entries| entries.iter().all(|entry| entry.is_null() || entry == "unknown"))
    {
        return &Value::Null;
    }
    value
}

pub(super) fn equivalent(left: &Value, right: &Value) -> bool
{
    match (left, right)
    {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a,b)| equivalent(a, b)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| equivalent(a,b))),
        _ => left == right,
    }
}

pub(super) fn display(value: &Value, depth: usize) -> String
{
    match value
    {
        Value::Null => "미정".to_owned(),
        Value::String(value) => value.clone(),
        Value::Bool(value) => if *value {"예"} else {"아니오"}.to_owned(),
        Value::Number(value) => display_number(value.as_f64().unwrap_or_default()),
        Value::Array(values) if values.is_empty() && depth < 2 => "기록 없음".to_owned(),
        Value::Array(values) if values.len() <= 8 && depth < 2 => values.iter().map(|value| display(value, depth + 1)).collect::<Vec<_>>().join("; "),
        Value::Array(values) => format!("원문 조건 {}개 (상세 보기)", values.len()),
        Value::Object(values) => format!("원문 조건 {}개 (상세 보기)", values.len()),
    }
}

fn impedance_display(impedance: &Value) -> String
{
    let Some(rows) = impedance.as_array().filter(|rows| !rows.is_empty()) else
    {
        return "미정".to_owned();
    };
    let ports = rows[0].as_array().into_iter().flatten().map(|pair| {
        if let (Some(real), Some(imaginary)) = (pair[0].as_f64(), pair[1].as_f64())
        {
            if imaginary == 0.0
            {
                return format!("{} ohm", display_number(real));
            }
            return format!("{} + j{} ohm", display_number(real), display_number(imaginary));
        }
        "미정".to_owned()
    }).collect::<Vec<_>>().join("; ");
    if rows[1..].iter().any(|row| !equivalent(row, &rows[0]))
    {
        return format!("{ports} (주파수별 값)");
    }
    ports
}

pub(super) fn display_number(value: f64) -> String
{
    display_significant_number(value,15)
}

/// @brief 같은 반올림과 지수 규칙으로 표시할 유효 숫자 개수를 적용한다.
pub(super) fn display_significant_number(value: f64, digits: usize) -> String
{
    let scientific = format!("{value:.precision$e}", precision = digits - 1);
    let (mantissa, exponent) = scientific.split_once('e').expect("과학 표기 문자열에 지수가 필요합니다.");
    let exponent: i32 = exponent.parse().expect("과학 표기의 지수는 정수입니다.");
    let trim = |number: String| {
        if number.contains('.')
        {
            return number.trim_end_matches('0').trim_end_matches('.').to_owned();
        }
        number
    };
    if (-4..digits as i32).contains(&exponent)
    {
        return trim(format!("{value:.scale$}", scale = (digits as i32 - 1 - exponent) as usize));
    }
    format!("{}e{exponent:+03}", trim(mantissa.to_owned()))
}
