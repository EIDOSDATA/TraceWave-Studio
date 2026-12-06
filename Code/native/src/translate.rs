//! @brief 직접 입력한 선형 도체의 위치를 원본의 SI 단위에서 변경한다.

use crate::{Error, LengthDisplayUnit, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use uuid::Uuid;

/// @brief 현재 개정에 적용할 독립 선형 도체의 평행 이동 요청이다.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MoveRequest
{
    pub request_key: Uuid,
    pub command_id: Uuid,
    pub expected_revision: Uuid,
    pub geometry_id: Uuid,
    pub dx_mm: f64,
    pub dy_mm: f64,
}

impl MoveRequest
{
    pub(crate) fn offsets_m(&self) -> Result<[f64; 2]>
    {
        let offsets = [self.dx_mm * 0.001, self.dy_mm * 0.001];
        if !self.dx_mm.is_finite() || !self.dy_mm.is_finite()
        {
            return Err(Error::Unit("이동량은 유한한 mm 값이어야 합니다."));
        }
        Ok(offsets)
    }
}

/// @brief 같은 요청 키와 본문에 대해 재반환할 개정과 영향 객체다.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MoveReceipt
{
    pub project_id: Uuid,
    pub new_revision: Uuid,
    pub revision_hash: String,
    pub changed_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) invalidation_set: Option<Vec<String>>,
}

pub(crate) fn translate(document: &mut Value, request: &MoveRequest) -> Result<()>
{
    if document["schema_version"] != "rfad.project/0.6"
    {
        return Err(Error::Version("선형 도체 편집은 rfad.project/0.6에서 지원합니다."));
    }
    let offsets = request.offsets_m()?;
    if offsets == [0.0, 0.0]
    {
        return Err(Error::Conflict("이동량이 0입니다."));
    }
    let extensions = document["extensions"].as_object()
        .ok_or(Error::Schema("프로젝트 확장 객체가 필요합니다."))?;
    if document.get("pcb").is_some()
        || extensions.iter().any(|(key, value)| {
            !matches!(key.as_str(), "rfad.network-library" | crate::project::ANNOTATION_EXTENSION)
                && !LengthDisplayUnit::is_view_extension(key, value)
        })
    {
        return Err(Error::Unsupported("연동 편집을 수반할 수 있는 프로젝트입니다."));
    }
    let geometry = document["geometry"].as_array_mut()
        .ok_or(Error::Schema("프로젝트 도형 목록이 필요합니다."))?;
    let identity = request.geometry_id.to_string();
    let shape = geometry.iter_mut().find(|shape| shape["id"].as_str() == Some(&identity))
        .ok_or(Error::Schema("프로젝트에 등록되지 않은 도체입니다."))?;
    if shape["kind"] != "line_path" || shape["role"] == "keepout"
    {
        return Err(Error::Unsupported("선형 도체의 이동만 지원합니다."));
    }
    for point in ["start", "end"]
    {
        translate_point(&mut shape[point],offsets)?;
    }
    if shape["start"][0]["value_si"].as_f64() == shape["end"][0]["value_si"].as_f64()
        && shape["start"][1]["value_si"].as_f64() == shape["end"][1]["value_si"].as_f64()
    {
        return Err(Error::Unit("이동 후 선형 도체의 두 끝점이 겹칩니다."));
    }
    Ok(())
}

/// @brief 원래 수량 단위를 유지하며 검증한 SI 거리만 좌표에 더한다.
pub(crate) fn translate_point(point: &mut Value, offsets: [f64;2]) -> Result<()>
{
    let coordinates = point.as_array_mut()
        .filter(|coordinates| coordinates.len() == 2)
        .ok_or(Error::Schema("시작점과 끝점에는 X/Y 좌표가 필요합니다."))?;
    for (coordinate, offset) in coordinates.iter_mut().zip(offsets)
    {
        let number = coordinate["value_si"].as_f64()
            .ok_or(Error::Conflict("미정이거나 매개변수에 연결된 좌표입니다."))?;
        if coordinate.get("parameter_id").is_some() || coordinate["dimension"] != "length"
        {
            return Err(Error::Conflict("고정 길이 좌표만 이동할 수 있습니다."));
        }
        if offset != 0.0
        {
            let moved = number + offset;
            if moved == number
            {
                return Err(Error::Unit("이동량이 좌표의 표현 정밀도보다 작습니다."));
            }
            coordinate["value_si"] = Value::Number(Number::from_f64(moved)
                .ok_or(Error::Unit("이동 후 좌표가 유한하지 않습니다."))?);
            coordinate["status"] = Value::String("user_entered".to_owned());
        }
    }
    Ok(())
}
