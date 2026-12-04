//! @brief 봉인 STEP의 상대 이동과 기판 목표점에 쓰는 원본 말단 경로를 검사한다.

use crate::{Error, Result};
use serde_json::{Value, json};

/// @brief 단일 원본 루트에서 시작하는 단계별 인스턴스 번호를 읽는다.
pub(super) fn path(value: &Value) -> Result<Vec<u8>>
{
    let nodes = value.as_array().filter(|path| (2..=8).contains(&path.len()))
        .ok_or(Error::Schema("STEP 말단에는 2~8단계의 원본 경로가 필요합니다."))?;
    if nodes[0].as_u64() != Some(1)
    {
        return Err(Error::Schema("STEP 원본 경로는 단일 루트 번호 1에서 시작해야 합니다."));
    }
    nodes.iter().map(|node| node.as_u64().filter(|index| (1..=32).contains(index)).map(|index| index as u8)
        .ok_or(Error::Schema("STEP 말단 경로 번호는 1~32여야 합니다."))).collect()
}

/// @brief 입력 폼의 점으로 구분한 STEP 경로를 원본 인덱스로 변환한다.
pub(super) fn parse_path(text: &str) -> Result<Vec<u8>>
{
    let parsed = text.split('.').map(|node| {
        if !(1..=2).contains(&node.len()) || !node.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(Error::Schema("STEP 말단 경로는 점으로 구분한 번호여야 합니다."));
        }
        node.parse::<u8>().map_err(|_| Error::Schema("STEP 말단 경로 번호를 읽을 수 없습니다."))
    }).collect::<Result<Vec<_>>>()?;
    path(&json!(parsed))
}

fn vector(row: &Value, limit: f64) -> Result<[f64; 3]>
{
    let row = row.as_array().filter(|items| items.len() == 3)
        .ok_or(Error::Geometry("STEP 말단의 X Y Z 배치 성분 세 개가 필요합니다."))?;
    let scalar = |index: usize| row[index].as_f64().filter(|value| value.is_finite() && value.abs() <= limit)
        .ok_or(Error::Geometry("STEP 말단의 이동 또는 회전이 유한한 허용 범위를 벗어났습니다."));
    Ok([scalar(0)?, scalar(1)?, scalar(2)?])
}

/// @brief 말단별 강체 배치를 검증하고 알 수 없는 면 맞춤을 작업자 입력에서 차단한다.
pub(crate) fn check_offsets(value: &Value) -> Result<()>
{
    let rows = value.as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Resource("외부 STEP의 말단 배치는 한 원본당 최대 16개입니다."))?;
    let mut prior = None;
    for row in rows
    {
        if row.get("mate").is_some()
        {
            return Err(Error::Unsupported("외부 STEP 말단의 상대 이동과 기판 목표점을 지원합니다."));
        }
        let board_target = row.get("target_origin_mm").is_some();
        let position_key = if board_target
        {
            "target_origin_mm"
        }
        else
        {
            "translation_mm"
        };
        let keys = row.as_object().ok_or(Error::Schema("STEP 말단 배치는 객체여야 합니다."))?;
        if !keys.contains_key(position_key) || keys.keys().any(|key| !["path", position_key, "rotation_deg"].contains(&key.as_str()))
        {
            return Err(Error::Schema("STEP 말단 배치의 위치, 회전 또는 경로 필드가 다릅니다."));
        }
        let current = path(&row["path"])?;
        if prior.as_ref().is_some_and(|prior| prior >= &current)
        {
            return Err(Error::Conflict("STEP 말단 경로는 중복 없이 번호 순서로 지정해야 합니다."));
        }
        prior = Some(current);
        let position = vector(&row[position_key], 1e6)?;
        let rotation = row.get("rotation_deg").map(|angles| vector(angles, 360.)).transpose()?.unwrap_or([0.; 3]);
        if !board_target && position.iter().all(|value| *value == 0.)
            && rotation.iter().all(|angle| angle.rem_euclid(360.) == 0.)
        {
            return Err(Error::Geometry("STEP 말단에서 실제로 바뀌는 이동 또는 회전이 필요합니다."));
        }
    }
    Ok(())
}

/// @brief 공개 편집 문자열에서 말단 경로, 상대 이동 또는 기판 목표점과 회전을 읽는다.
pub(super) fn parse_offsets(text: &str) -> Result<Value>
{
    let mut parsed = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty())
    {
        if parsed.len() >= 16
        {
            return Err(Error::Resource("외부 STEP의 말단 배치는 원본당 최대 16개입니다."));
        }
        let columns = line.split_whitespace().collect::<Vec<_>>();
        if columns.get(1).is_some_and(|value| matches!(*value, "plane" | "axis"))
        {
            return Err(Error::Unsupported("외부 STEP 말단의 상대 이동과 기판 목표점을 지원합니다."));
        }
        let board_target = columns.get(1) == Some(&"=");
        let start = if board_target {2} else {1};
        let scalars = columns.get(start..).filter(|tail| matches!(tail.len(), 3 | 6))
            .ok_or(Error::Schema("말단 경로 뒤에 위치 및 선택 회전의 X Y Z 성분을 입력하십시오."))?;
        let path_value = parse_path(columns[0])?;
        let values = scalars.iter().map(|text| text.parse::<f64>().ok().filter(|value| value.is_finite())
            .ok_or(Error::Unit("STEP 말단 배치에는 유한한 숫자가 필요합니다."))).collect::<Result<Vec<_>>>()?;
        let mut row = json!({"path":path_value});
        row[if board_target {"target_origin_mm"} else {"translation_mm"}] = json!(values[..3]);
        if values.len() == 6
        {
            row["rotation_deg"] = json!(values[3..]);
        }
        parsed.push((path_value, row));
    }
    if parsed.is_empty()
    {
        return Ok(Value::Null);
    }
    parsed.sort_by(|left, right| left.0.cmp(&right.0));
    let result = json!(parsed.into_iter().map(|(_, row)| row).collect::<Vec<_>>());
    check_offsets(&result)?;
    Ok(result)
}

/// @brief 적용할 경로가 검토한 STEP 원본의 실제 말단에 있는지 대조한다.
pub(super) fn check_inspection(offsets: &Value, inspection: &Value) -> Result<()>
{
    let instances = inspection["assembly_instances"].as_array()
        .ok_or(Error::Integrity("STEP 미리보기의 원본 조립 노드를 찾을 수 없습니다."))?;
    if offsets.as_array().into_iter().flatten().any(|offset| !is_leaf(instances, &offset["path"]))
    {
        return Err(Error::Conflict("검토한 외부 STEP에서 지정한 말단 부품 경로를 찾을 수 없습니다."));
    }
    Ok(())
}

/// @brief 원본 인스턴스 목록에서 고체 말단 경로를 확인한다.
pub(super) fn is_leaf(instances: &[Value], path: &Value) -> bool
{
    instances.iter().any(|item| item["assembly"] == false && item["path"] == *path)
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn offsets_keep_the_original_path_and_rotation_order()
    {
        let values = parse_offsets("1.1.2 = 60 40 11 0 90 0\r\n1.1.1 2 -1 3 0 0 90").unwrap();
        assert_eq!(values[0], json!({"path":[1,1,1],"translation_mm":[2.0,-1.0,3.0],"rotation_deg":[0.0,0.0,90.0]}));
        assert_eq!(values[1], json!({"path":[1,1,2],"target_origin_mm":[60.0,40.0,11.0],"rotation_deg":[0.0,90.0,0.0]}));
        let incomplete = json!({"assembly_instances":[{"path":[1,1,1],"assembly":false},{"path":[1,1,2],"assembly":true}]});
        assert!(matches!(check_inspection(&values, &incomplete), Err(Error::Conflict(_))));
        assert!(matches!(parse_offsets("1.1.1 1 0 0\n1.1.1 2 0 0"), Err(Error::Conflict(_))));
    }
}
