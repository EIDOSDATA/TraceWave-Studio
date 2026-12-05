//! @brief 직접 도체 편집에서 제조 참조와 아직 이식 중인 연동 동작의 경계를 검사한다.

use super::rows;
use crate::project::footprint_metadata::physical_value;
use crate::{Error, Result};
use serde_json::Value;

pub(super) fn check(document: &Value, id: &str, previous: Option<&Value>, next: Option<&Value>) -> Result<()>
{
    if previous == next
    {
        return Ok(());
    }
    pattern(document, id, previous, next)?;
    pcb(document, id, next)?;
    let before_physical = physical_value(document, previous.unwrap_or(&Value::Null))?;
    let after_physical = physical_value(document, next.unwrap_or(&Value::Null))?;
    if before_physical != after_physical
    {
        constrained(document, id)?;
    }
    copper(document, id, previous, next, before_physical != after_physical)
}

fn pattern(document: &Value, id: &str, previous: Option<&Value>, next: Option<&Value>) -> Result<()>
{
    let records = rows(&document["extensions"]["rfad.precision-origin"]["records"]);
    for feature in records.iter().filter(|row| row["engine"]["linked_pattern"] == true)
    {
        if records.iter().any(|later| later["engine"]["pattern_parent"] == feature["id"])
            || !rows(&feature["after"]).iter().any(|row| row["id"] == id)
        {
            continue;
        }
        if next.is_none()
        {
            return Err(Error::Conflict("반복의 일부를 삭제하려면 먼저 반복 연결을 해제하세요.").at_field("selection_ids"));
        }
        let mut seed = feature;
        for _ in 0..records.len()
        {
            let Some(parent) = seed["engine"]["pattern_parent"].as_str().and_then(|id| records.iter().find(|row| row["id"] == id)) else
            {
                break;
            };
            seed = parent;
        }
        if rows(&seed["selection_ids"]).iter().any(|selection| selection == id)
        {
            return Err(Error::Unsupported("반복 사본 갱신을 연결한 뒤 반복 원본을 편집할 수 있습니다.").at_field("selection_ids"));
        }
        if without_name(previous) != without_name(next)
        {
            return Err(Error::Conflict("연결된 사본의 형상은 반복 원본 또는 반복 설정에서 편집하세요.").at_field("selection_ids"));
        }
    }
    Ok(())
}

fn without_name(row: Option<&Value>) -> Option<Value>
{
    row.map(|row| {
        let mut displayed = row.as_object().cloned().unwrap_or_default();
        displayed.remove("name");
        Value::Object(displayed)
    })
}

fn constrained(document: &Value, id: &str) -> Result<()>
{
    let extensions = &document["extensions"];
    let groups = rows(&extensions["rfad.sketch-constraints"]["groups"]);
    if groups.iter().any(|group| group["datum"]["id"] == id
        || rows(&group["selection_ids"]).iter().any(|selected| selected == id)
        || ["constraints", "protected"].iter().flat_map(|key| rows(&group[*key])).any(|relation|
            rows(&relation["refs"]).iter().any(|anchor| anchor["id"] == id)))
    {
        return Err(Error::Conflict("보존한 스케치 관계를 확인한 뒤 도체를 편집하십시오.").at_field("constraints"));
    }
    let dimensions = rows(&extensions["rfad.smart-dimensions"]["items"]);
    if dimensions.iter().any(|item| item["mode"] == "driving" && rows(&item["anchors"]["ids"]).iter().any(|anchor| anchor == id))
    {
        return Err(Error::Conflict("구동 스마트 치수의 기준을 유지해야 합니다.").at_field("anchors"));
    }
    Ok(())
}

fn pcb(document: &Value, id: &str, next: Option<&Value>) -> Result<()>
{
    let model = &document["pcb"];
    if next.is_none() && rows(&model["footprints"]).iter().any(|footprint| rows(&footprint["members"]).iter()
        .any(|member| member["collection"] == "geometry" && member["id"] == id))
    {
        return Err(Error::Conflict("소유한 멤버 삭제는 풋프린트의 명시 편집으로 처리하십시오.").at_field("pcb.footprints.members"));
    }
    let next = next.unwrap_or(&Value::Null);
    for hole in rows(&model["holes"])
    {
        let plating = &hole["plating"];
        if rows(&plating["pad_ids"]).iter().any(|pad| pad == id)
        {
            let field = format!("pcb.holes.{}.plating.pad_ids", hole["id"].as_str().unwrap_or_default());
            require_kind(next, "pad", &field)?;
            if next["net_id"] != plating["net_id"]
            {
                return Err(Error::at_path("E_CONFLICT", "도금 홀과 연결 패드의 net이 다릅니다.", &field));
            }
        }
    }
    for aperture in rows(&model["apertures"])
    {
        if aperture["definition"]["pad_id"] == id
        {
            require_kind(next, "pad", &format!("pcb.apertures.{}.definition.pad_id", aperture["id"].as_str().unwrap_or_default()))?;
        }
    }
    let geometry = |identity: &Value| rows(&document["geometry"]).iter().find(|row| row["id"] == *identity).unwrap_or(&Value::Null);
    for footprint in rows(&model["footprints"])
    {
        let field = format!("pcb.footprints.{}.pins", footprint["id"].as_str().unwrap_or_default());
        for pin in rows(&footprint["pins"])
        {
            let pads = rows(&pin["pad_ids"]);
            if pin["hole_id"] == id
            {
                require_kind(next, "via", &format!("{field}.hole_id"))?;
                if pads.first().is_some_and(|pad| geometry(pad)["net_id"] != next["net_id"])
                {
                    return Err(Error::at_path("E_CONFLICT", "핀의 홀/패드 net이 다릅니다.", &format!("{field}.hole_id")));
                }
            }
            if pads.iter().any(|pad| pad == id)
            {
                require_kind(next, "pad", &format!("{field}.pad_ids"))?;
                if pads.iter().filter(|pad| *pad != id).any(|pad| geometry(pad)["net_id"] != next["net_id"])
                {
                    return Err(Error::at_path("E_CONFLICT", "같은 핀의 패드 net이 다릅니다.", &format!("{field}.pad_ids")));
                }
                let pin_hole = &pin["hole_id"];
                if !pin_hole.is_null()
                {
                    let net = rows(&model["holes"]).iter().find(|hole| hole["id"] == *pin_hole)
                        .map_or(&geometry(pin_hole)["net_id"], |hole| &hole["plating"]["net_id"]);
                    if *net != next["net_id"]
                    {
                        return Err(Error::at_path("E_CONFLICT", "핀의 홀/패드 net이 다릅니다.", &format!("{field}.hole_id")));
                    }
                }
            }
        }
    }
    Ok(())
}

fn require_kind(row: &Value, kind: &str, field: &str) -> Result<()>
{
    if row["kind"] != kind
    {
        return Err(Error::at_path("E_SCHEMA", "제조 기록이 참조하는 설계 객체가 없거나 종류가 다릅니다.", field));
    }
    Ok(())
}

fn copper(document: &Value, id: &str, previous: Option<&Value>, next: Option<&Value>, physical: bool) -> Result<()>
{
    let extension = &document["extensions"];
    let records = rows(&extension["rfad.precision-origin"]["records"]);
    let layers = rows(&document["stackup"]);
    for feature in records.iter().filter(|record| record["operation"] == "copper_pour" && !records.iter().any(|later|
        matches!(later["operation"].as_str(), Some("copper_pour" | "restore_copper_outline"))
            && later["engine"]["pour_parent"] == record["id"]))
    {
        let Some(owner) = rows(&feature["selection_ids"]).first().and_then(Value::as_str) else
        {
            return Err(Error::Integrity("구리면 원본 ID가 없습니다."));
        };
        let members = rows(&extension["rfad.copper-islands"]["owners"][owner]);
        if owner == id || members.iter().any(|member| member == id)
        {
            let Some((before, after)) = previous.zip(next) else
            {
                return Err(Error::Conflict("원래 경계를 복원한 뒤 자동 채움 영역을 삭제하세요.").at_field("selection_ids"));
            };
            if ["outer", "holes", "net_id", "layer_id"].iter().any(|name| before[*name] != after[*name])
            {
                return Err(Error::Conflict("원래 경계를 복원한 뒤 구리면 외곽, 넷과 층을 편집하세요.").at_field("selection_ids"));
            }
            if owner != id && without_name(previous) != without_name(next)
            {
                return Err(Error::Conflict("파생 구리 섬의 속성은 원래 채움 정의에서 변경하세요.").at_field("selection_ids"));
            }
            if physical
            {
                return Err(Error::Unsupported("구리면 재채움을 연결한 뒤 원본의 물리 속성을 편집할 수 있습니다.").at_field("geometry"));
            }
            continue;
        }
        if !physical
        {
            continue;
        }
        let zone = rows(&document["geometry"]).iter().find(|row| row["id"] == owner)
            .ok_or(Error::Integrity("활성 구리면의 원래 도체를 찾을 수 없습니다."))?;
        let order = |identity: &Value| layers.iter().find(|layer| layer["id"] == *identity)
            .and_then(|layer| layer["order"].as_u64());
        if previous.into_iter().chain(next).any(|row| {
            row["net_id"] != zone["net_id"] && (row["layer_id"] == zone["layer_id"] || (row["kind"] == "via"
                && order(&row["layer_id"]).zip(order(&row["end_layer_id"])).zip(order(&zone["layer_id"]))
                    .is_some_and(|((first,last), layer)| (first..=last).contains(&layer))))
        })
        {
            return Err(Error::Unsupported("구리면 재채움을 연결한 뒤 영향이 있는 도체를 편집할 수 있습니다.").at_field("geometry"));
        }
    }
    Ok(())
}
