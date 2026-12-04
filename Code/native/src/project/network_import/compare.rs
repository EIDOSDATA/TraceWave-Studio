//! @brief 현재 개정의 두 복소 자료에서 공개 라이브러리 비교 응답을 만든다.

use super::*;
use crate::project::network_page::ComplexComparison;

impl Project
{
    /// @brief 원래 자료, 명시 포트 대응과 실제 주파수를 확인해 복소 차이를 읽는다.
    pub(crate) fn read_network_comparison(&self, expected: Uuid, left: Uuid, right: Uuid, input: &Value) -> Result<Value>
    {
        let (left,left_entry) = self.current_network_record(expected,left)?;
        let (right,right_entry) = self.current_network_record(expected,right)?;
        let left_table = NetworkPage::decode(&left)?;
        let right_table = NetworkPage::decode(&right)?;
        let order = input["right_port_order"].as_array().filter(|order| order.len() <= 12)
            .ok_or(Error::Schema("오른쪽 포트 대응에 최대 12개의 정수를 지정하십시오."))?;
        let right_port_order = order.iter().map(index).collect::<Result<Vec<_>>>()?;
        let query = ComplexComparison {channel:[index(&input["row"])?,index(&input["column"])?],right_port_order,
            offset:index(&input["offset"])?,limit:index(&input["limit"])?};
        let mut output = left_table.compare_library(&right_table,[&left["reference_planes"],&right["reference_planes"]],&query)?;
        output["profile"] = json!("rfad.network-comparison/0.1");
        output["left"] = left_entry;
        output["right"] = right_entry;
        output["conditions_equal"] = json!(conditions_equal(&left["conditions"],&right["conditions"]));
        if canonical_bytes(&output)?.len() > 256 * 1024
        {
            return Err(Error::Resource("복소 원본과 비교의 공개 응답 상한을 초과했습니다."));
        }
        Ok(output)
    }
}

fn index(value: &Value) -> Result<usize>
{
    value.as_u64().and_then(|number| usize::try_from(number).ok())
        .ok_or(Error::Schema("복소 비교의 채널과 조회 범위에는 0 이상의 정수가 필요합니다."))
}

/// @brief 원래 조건 배열과 객체에서 수치값이 같은지 확인한다.
fn conditions_equal(left: &Value, right: &Value) -> bool
{
    match (left,right)
    {
        (Value::Number(a),Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a),Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a,b)| conditions_equal(a,b)),
        (Value::Object(a),Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key,a)| {
            b.get(key).is_some_and(|b| conditions_equal(a,b))
        }),
        _ => left == right,
    }
}
