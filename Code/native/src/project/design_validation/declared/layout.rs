//! @brief 생성할 도체의 실제 윤곽을 설치 영역, 기판과 봉인된 장애물에 대조한다.

use super::{Board, Footprint, id, rows};
use crate::{Error, Result};
use serde_json::Value;
use std::collections::BTreeMap;

pub(in crate::project) struct LayoutRejection
{
    pub code: &'static str,
    pub message: String,
}

impl LayoutRejection
{
    fn new(code: &'static str, message: impl Into<String>) -> Self
    {
        Self {code, message: message.into()}
    }
}

/// @brief DRC와 동일한 경계 연산으로 두 도체의 접촉과 명시 최소 간격을 검사한다.
pub(in crate::project) fn layout_clearance(document: &Value, probe: &Value, additions: &Value, binding: &Value,
    region: [f64; 4], clearance: f64) -> Result<Option<LayoutRejection>>
{
    let Some(board) = Board::read(document) else
    {
        return Ok(Some(LayoutRejection::new("E_CHECK_UNKNOWN", "기판 외곽이 미정입니다.")));
    };
    let order: BTreeMap<_, _> = rows(&document["stackup"]).iter().filter(|layer| layer["role"] == "conductor")
        .filter_map(|layer| Some((id(layer), layer["order"].as_i64()?))).collect();
    let target = binding["layer_id"].as_str().ok_or(Error::Schema("배치 후보의 도체 층이 필요합니다."))?;
    let selected = order.get(target).ok_or(Error::Conflict("기존 도체 층을 선택하십시오."))?;
    let board_frame = &document["board"]["frame_id"];
    let same_layer = |object: &&Value|
    {
        if object["kind"] != "via"
        {
            return object["layer_id"] == target;
        }
        let start = object["layer_id"].as_str().and_then(|layer| order.get(layer));
        let end = object["end_layer_id"].as_str().and_then(|layer| order.get(layer));
        start.zip(end).is_some_and(|(start, end)| start.min(end) <= selected && selected <= start.max(end))
    };
    let mut obstacles = Vec::new();
    for object in rows(&document["geometry"]).iter().filter(same_layer)
    {
        if object["frame_id"] != binding["frame_id"]
        {
            return Ok(Some(LayoutRejection::new("E_CONFLICT", "선택 층의 기존 도체 좌표계를 먼저 확인하십시오.")));
        }
        let Some(shape) = Footprint::from_geometry(document, object, None) else
        {
            return Ok(Some(LayoutRejection::new("E_CHECK_UNKNOWN", "기존 도체의 표시 치수가 미정입니다.")));
        };
        obstacles.push(shape);
    }
    let mechanical_rows = rows(&document["board"]["cutouts"]).iter().chain(rows(&document["pcb"]["holes"]));
    if mechanical_rows.clone().any(|row| &row["frame_id"] != board_frame)
    {
        return Ok(Some(LayoutRejection::new("E_CONFLICT", "기판과 다른 좌표계의 기계 가공 위치를 먼저 확인하세요.")));
    }
    let machined = mechanical_rows.map(|source| Footprint::from_pcb_feature(document, source, &source["shape"]))
        .collect::<Result<Vec<_>>>()?;

    let mut keepouts = BTreeMap::new();
    let mut budget = 200_000;
    let [left, bottom, right, top] = region;
    for object in rows(additions)
    {
        let Some(shape) = Footprint::from_geometry(probe, object, None) else
        {
            return Ok(Some(LayoutRejection::new("E_CHECK_UNKNOWN", "생성 도체의 표시 치수가 미정입니다.")));
        };
        let Some((margin, _)) = board.clearance(&shape) else
        {
            return Ok(Some(LayoutRejection::new("E_CHECK_UNSUPPORTED", "다각형 외곽과 맞닿은 경계의 포함 여부는 미평가입니다.")));
        };
        if margin < -shape.guard
        {
            return Ok(Some(LayoutRejection::new("E_GEOMETRY", "생성 도체가 실제 기판 외곽을 벗어납니다.")));
        }
        let [a, b, c, d] = shape.bounds;
        if (a - left).min(b - bottom).min(right - c).min(top - d) < -shape.guard
        {
            return Ok(Some(LayoutRejection::new("E_GEOMETRY", "생성 도체가 지정한 설치 영역을 벗어납니다.")));
        }
        let kind = match object["kind"].as_str()
        {
            Some("planar_region") => "copper_pours",
            Some("pad") => "pads",
            _ => "tracks",
        };
        if let std::collections::btree_map::Entry::Vacant(entry) = keepouts.entry(kind)
        {
            let mut shapes = Vec::new();
            for item in rows(&document["pcb"]["keepouts"]).iter().filter(|item| item["prohibit"][kind] == true
                && (item["all_conductor_layers"] == true || rows(&item["layer_ids"]).iter().any(|layer| layer == target)))
            {
                if &item["frame_id"] != board_frame
                {
                    return Ok(Some(LayoutRejection::new("E_CONFLICT", "기판과 다른 좌표계의 금지 영역 위치를 먼저 확인하세요.")));
                }
                shapes.push(Footprint::from_pcb_feature(document, item, &item["shape"])?);
            }
            entry.insert(shapes);
        }
        for obstacle in obstacles.iter().chain(&keepouts[kind]).chain(&machined)
        {
            let distance = shape.separation(obstacle, &mut budget)?.distance;
            let guard = shape.guard.max(obstacle.guard);
            if distance <= guard || distance + guard < clearance
            {
                let identity = id(obstacle.source);
                return Ok(Some(LayoutRejection::new("E_GEOMETRY",
                    format!("기존 도체, 절삭 또는 금지 영역 {identity}의 간격이 부족합니다."))));
            }
        }
    }
    Ok(None)
}
