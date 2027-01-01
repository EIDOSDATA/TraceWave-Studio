//! @brief 오름차순인 두 표본 목록에서 같은 주파수를 맞춘 뒤 그 사이의 변경만 대조한다.

use super::{Value, compare::Difference, rows, source_status, text};
use std::cmp::Ordering;

/// @brief 보존 개정의 SI 값을 그 개정에서 지정한 표시 단위와 입력 상태로 읽는다.
pub(super) fn quantity(value: &Value, impedance: bool) -> String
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
        _ if impedance => (1., "Ω"),
        _ => (1., "Hz"),
    };
    format!("{} {unit} · {}", number / scale, source_status(text(&value["status"])))
}

/// @brief 같은 수치와 상태에서도 출처만 달라졌으면 서로 다른 첫 원문을 함께 표시한다.
fn description(index: usize, point: &Value, other: Option<&Value>) -> String
{
    let mut label = format!("{}번 · {}", index + 1, quantity(point, false));
    if let Some(other) = other
        && point["value_si"] == other["value_si"]
        && point["source_refs"] != other["source_refs"]
    {
        let left = rows(&point["source_refs"]);
        let right = rows(&other["source_refs"]);
        let first = left.iter().zip(right).take_while(|(a, b)| a == b).count();
        let source = left.get(first).map_or("없음", text);
        label.push_str(&format!("\n출처 {}번 · {source}", first + 1));
    }
    label
}

/// @brief 수치가 같아도 출처나 입력 상태까지 달라진 경우에 단위만 변경했다고 표시하지 않는다.
fn sample_title(left: &Value, right: &Value) -> &'static str
{
    let (Some(a), Some(b)) = (left["value_si"].as_f64(), right["value_si"].as_f64()) else
    {
        return "표본";
    };
    if a != b
    {
        return "주파수 변경";
    }
    if left["display_unit"].is_string() && right["display_unit"].is_string()
        && left["display_unit"] != right["display_unit"]
        && left["source_refs"] == right["source_refs"] && left["status"] == right["status"]
        && left["dimension"] == right["dimension"]
    {
        return "표시 단위만 변경";
    }
    "표본"
}

/// @brief 두 주파수 사이에서 맞은편 값이 없는 항목은 추가 또는 삭제로 구별한다.
fn change(before: Option<(usize, &Value)>, after: Option<(usize, &Value)>) -> Difference
{
    let title = match (before, after)
    {
        (None, _) => "표본 추가",
        (_, None) => "표본 삭제",
        (Some((_,left)), Some((_,right))) => sample_title(left, right),
    };
    let cell = |item: Option<(usize, &Value)>, other: Option<(usize, &Value)>|
    {
        item.map_or_else(|| "해당 없음".to_owned(), |(index, value)|
        {
            description(index, value, other.map(|(_, row)| row))
        })
    };
    Difference
    {
        id: "sampling",
        title,
        before: cell(before, after),
        after: cell(after, before),
        changed: true,
        sample: true,
    }
}

/// @brief 공통 주파수 사이의 연속된 구간을 각 개정의 표시 순서대로 짝짓는다.
fn interval(left: &[Value], right: &[Value], start: (usize, usize), end: (usize, usize), output: &mut Vec<Difference>)
{
    let a = left[start.0..end.0].iter().enumerate();
    let b = right[start.1..end.1].iter().enumerate();
    let mut a = a.map(|(i, value)| (start.0 + i, value));
    let mut b = b.map(|(i, value)| (start.1 + i, value));
    for _ in 0..a.len().max(b.len())
    {
        output.push(change(a.next(), b.next()));
    }
}

/// @brief 앞에 표본 하나를 끼워 넣어도 뒤의 동일한 수량을 전부 변경으로 기록하지 않는다.
pub(super) fn compare(left: &[Value], right: &[Value], output: &mut Vec<Difference>)
{
    let (mut i, mut j) = (0, 0);
    let mut start = (0, 0);
    while let (Some(a), Some(b)) = (left.get(i), right.get(j))
    {
        let (Some(hz), Some(other)) = (a["value_si"].as_f64(), b["value_si"].as_f64()) else
        {
            break;
        };
        match hz.total_cmp(&other)
        {
            Ordering::Less =>
            {
                i += 1;
            }
            Ordering::Greater =>
            {
                j += 1;
            }
            Ordering::Equal =>
            {
                interval(left, right, start, (i, j), output);
                if a != b
                {
                    output.push(change(Some((i, a)), Some((j, b))));
                }
                i += 1;
                j += 1;
                start = (i, j);
            }
        }
    }
    interval(left, right, start, (left.len(), right.len()), output);
}
