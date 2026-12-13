//! @brief 데스크톱 검토에서 원본 도체층과 XNC 출력 격자 좌표를 연결한다.

use super::{Value, json, model};

#[cfg(test)]
mod tests;

/// @brief CAM의 L1은 맨 위 도체다. 유전체와 마스크는 도체층 번호에 넣지 않는다.
fn layer(conductors: &[&Value], id: &Value) -> Option<Value>
{
    let key = id.as_str()?;
    let (index, source) = conductors.iter().rev().enumerate().find(|(_, item)| item["id"] == key)?;
    Some(json!({"id":id,"name":source["name"],"number":index + 1}))
}

/// @brief 원본 비아는 시작·끝 순서를 유지하고 전체 관통으로 명시된 가공 홀만 양면에 연결한다.
pub(super) fn span(conductors: &[&Value], source: &Value) -> Value
{
    let count = conductors.len();
    let (start, end) = if source["kind"] == "via"
    {
        (&source["layer_id"], &source["end_layer_id"])
    }
    else if source["span"]["kind"] == "through_base_stackup" && count > 0
    {
        (&conductors[count - 1]["id"], &conductors[0]["id"])
    }
    else
    {
        return Value::Null;
    };
    let Some((first, last)) = layer(conductors, start).zip(layer(conductors, end)) else
    {
        return Value::Null;
    };
    let through = (first["number"] == 1 && last["number"] == count)
        || (last["number"] == 1 && first["number"] == count);
    json!({"start":first,"end":last,"conductor_count":count,"through":through})
}

/// @brief 원본 지름을 다시 양자화하지 않고 출력기가 쓸 정수 좌표에서 mm 표시값을 얻는다.
pub(super) fn path(shape: &model::DrillShape) -> Value
{
    let mm = |point: &model::Grid| point.map(|raw| raw as f64 / model::UNITS);
    match shape
    {
        model::DrillShape::Circle(center) => json!({"center_mm":mm(center)}),
        model::DrillShape::Slot {start, end} => json!({"start_mm":mm(start),"end_mm":mm(end)}),
    }
}
