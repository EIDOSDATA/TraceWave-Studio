//! @brief 봉인 STEP의 상대 이동과 기판 목표점에 쓰는 원본 말단 경로를 검사한다.

use crate::{Error, Result};
use serde_json::Value;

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
