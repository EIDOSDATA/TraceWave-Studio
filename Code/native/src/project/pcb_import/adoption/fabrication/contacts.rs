//! @brief 제조 원문의 명시 패드·관통 홀과 실장 핀 소유 관계를 적용한다.

use super::*;

const POSITION_TOLERANCE_MM: f64 = 2e-6;
const PAD_CONFLICT: Error = Error::Conflict("같은 위치의 기존 패드와 형상 또는 넷이 다릅니다.");
const HOLE_CONFLICT: Error = Error::Conflict("같은 위치의 기존 홀과 지름, 도금 또는 패드 연결이 다릅니다.");
const THROUGH_SPAN: Error = Error::Schema("관통 홀 양끝을 현재 보드의 바깥 도체층에 대응하십시오.");

type PadIds<'a> = BTreeMap<&'a str,Uuid>;

/// @brief 원문 패드와 홀을 기존 형상과 대조하고 명시 패드 ID를 핀 대응용으로 보존한다.
pub(super) fn append<'a>(store: &mut Store<'_>, mapping: &Mapping<'_>, pads: &'a [Value], holes: &[Value]) -> Result<PadIds<'a>>
{
    let mut ids = BTreeMap::new();
    for item in pads
    {
        let source = field(&item["source_id"])?;
        let layer = conductor(store.document,mapping,field(&item["layer"])?)?;
        let net = mapping.net(source_net(item)?)?;
        let reference = model::reference(store.upload,source);
        let center = model::read_point(&item["center_mm"])?;
        let size = item.get("size_mm").map_or_else(|| Ok([model::number(&item["diameter_mm"])?;2]),model::read_point)?;
        let rotation = item.get("rotation_deg").map_or(Ok(0.0),model::number)?;
        let shape = item.get("pad_shape").map_or(Ok("circle"),field)?;
        let mut row = model::geometry(store.frame,"pad",layer,net);
        row["pad_shape"] = json!(shape);
        row["center"] = model::point(center,&reference);
        row["size"] = model::point(size,&reference);
        row["rotation"] = model::angle(rotation,&reference);
        let id = if let Some(id) = find_pad(store.document,&row,center,size,rotation)?
        {
            store.bind(source,"geometry",id);
            id
        }
        else
        {
            store.append(Section::Geometry,source,"",row)?
        };
        if ids.insert(source,id).is_some()
        {
            return Err(BAD_REPORT);
        }
    }
    if !holes.is_empty()
    {
        let ends = conductor_ends(store.document)?;
        for item in holes
        {
            hole(store,mapping,item,ends,&ids)?;
        }
    }
    Ok(ids)
}

fn find_pad(document: &Value, expected: &Value, center: Point, size: Point, rotation: f64) -> Result<Option<Uuid>>
{
    let mut matches = rows(&document["geometry"])?.iter().filter(|row| {
        ["kind","layer_id","frame_id"].iter().all(|&key| row[key] == expected[key]) && same_center(document,&row["center"],center)
    });
    let Some(row) = matches.next() else
    {
        return Ok(None);
    };
    let dims = stored_point(document,&row["size"]).map_err(|_| PAD_CONFLICT)?;
    let angle = if expected["pad_shape"] == "rectangle"
    {
        stored_quantity(document,&row["rotation"],"angle","deg").map_err(|_| PAD_CONFLICT)?
    }
    else
    {
        0.0
    };
    if matches.next().is_some() || row["pad_shape"] != expected["pad_shape"] || row["net_id"] != expected["net_id"]
        || dims.into_iter().zip(size).any(|(actual,ideal)| (actual-ideal).abs() > POSITION_TOLERANCE_MM)
        || angle_difference(angle,rotation,180.0) > 1e-6
    {
        return Err(PAD_CONFLICT);
    }
    Ok(Some(identity(&row["id"])?))
}

fn conductor_ends(document: &Value) -> Result<[Uuid;2]>
{
    let mut layers = rows(&document["stackup"])?.iter().filter(|row| row["role"] == "conductor").collect::<Vec<_>>();
    layers.sort_by_key(|row| row["order"].as_u64());
    if layers.len() < 2
    {
        return Err(THROUGH_SPAN);
    }
    Ok([identity(&layers[0]["id"])?,identity(&layers[layers.len()-1]["id"])?])
}

fn hole(store: &mut Store<'_>, mapping: &Mapping<'_>, item: &Value, ends: [Uuid;2], ids: &PadIds<'_>) -> Result<()>
{
    let source = field(&item["source_id"])?;
    let layers = rows(&item["span"])?.iter().map(|name| {
        let target = conductor(store.document,mapping,field(name)?)?;
        Uuid::parse_str(target).map_err(|_| BAD_REPORT)
    }).collect::<Result<BTreeSet<_>>>()?;
    if layers != BTreeSet::from(ends)
    {
        return Err(THROUGH_SPAN);
    }
    let plating = field(&item["plating"])?;
    let net = if plating == "plated"
    {
        mapping.net(source_net(item)?)?
    }
    else
    {
        None
    };
    let pads = rows(&item["pads"])?.iter().map(|row| ids.get(field(row)?).copied().ok_or(BAD_REPORT)).collect::<Result<Vec<_>>>()?;
    let center = model::read_point(&item["center_mm"])?;
    let diameter = model::number(&item["diameter_mm"])?;
    let mut matches = rows(&store.document["pcb"]["holes"])?.iter().filter(|row| {
        row["frame_id"] == json!(store.frame) && same_center(store.document,&row["shape"]["center"],center)
    });
    if let Some(row) = matches.next()
    {
        let saved = &row["plating"];
        let bore = stored_quantity(store.document,&row["shape"]["diameter"],"length","mm");
        if matches.next().is_some() || row["shape"]["kind"] != "circle" || saved["state"] != plating || saved["net_id"] != json!(net)
            || !bore.is_ok_and(|width| (width-diameter).abs() <= POSITION_TOLERANCE_MM)
            || !pads.iter().all(|id| rows(&saved["pad_ids"]).is_ok_and(|values| values.contains(&json!(id))))
        {
            return Err(HOLE_CONFLICT);
        }
        let id = identity(&row["id"])?;
        store.bind(source,"pcb.holes",id);
    }
    else
    {
        let reference = model::reference(store.upload,source);
        let missing = model::quantity(None,"length","mm",&reference);
        let shape = json!({"kind":"circle","center":model::point(center,&reference),"diameter":model::length(diameter,&reference)});
        let row = json!({"shape":shape,"frame_id":store.frame,"span":{"kind":"through_base_stackup"},"tool_diameter":missing,
            "surface_cut_ids":[],"plating":{"state":plating,"thickness":missing,"material_ref":null,"net_id":net,"pad_ids":pads}});
        store.append(Section::Hole,source,"",row)?;
    }
    Ok(())
}

/// @brief 앞·뒷면 및 표시값을 보존해 기존 실장과 연결하고 원문에 명시된 핀만 대응한다.
pub(super) fn placements(store: &mut Store<'_>, items: &[Value], pads: &PadIds<'_>) -> Result<()>
{
    let mut owners = BTreeMap::new();
    for row in rows(&store.document["pcb"]["footprints"])?
    {
        let id = identity(&row["id"])?;
        for member in rows(&row["members"])?.iter().filter(|member| member["collection"] == "geometry")
        {
            owners.insert(identity(&member["id"])?,id);
        }
    }
    for item in items
    {
        let id = placement(store,item)?;
        for pin in rows(&item["pins"])?
        {
            if let Some(pad) = pads.get(field(&pin["source_id"])?).copied()
            {
                link_pin(store,id,pad,field(&pin["number"])?,&mut owners)?;
            }
        }
    }
    Ok(())
}

fn placement(store: &mut Store<'_>, item: &Value) -> Result<Uuid>
{
    let source = field(&item["source_id"])?;
    let label = field(&item["reference"])?;
    let side = field(&item["side"])?;
    let origin = model::read_point(&item["origin_mm"])?;
    let rotation = model::number(&item["rotation_deg"])?;
    let mut existing = rows(&store.document["pcb"]["footprints"])?.iter().filter(|row| row["reference"] == label);
    if let Some(row) = existing.next()
    {
        let saved = &row["placement"];
        let angles_match = stored_quantity(store.document,&saved["rotation"],"angle","deg")
            .is_ok_and(|angle| angle_difference(angle,rotation,360.0) <= 1e-5);
        let first_value = row["value"].as_str().filter(|value| !value.is_empty());
        let other_value = item["value"].as_str().filter(|value| !value.is_empty());
        if existing.next().is_some() || saved["side"] != side || !angles_match || !same_center(store.document,&saved["origin"],origin)
            || first_value.zip(other_value).is_some_and(|(first,other)| first != other)
        {
            return Err(Error::Conflict("같은 참조 번호의 기존 실장 면, 위치, 회전 또는 표시값이 다릅니다."));
        }
        let id = identity(&row["id"])?;
        store.bind(source,"pcb.footprints",id);
        return Ok(id);
    }
    let reference = model::reference(store.upload,source);
    let placement = json!({"origin":model::point(origin,&reference),"side":side,"rotation":model::angle(rotation,&reference)});
    let row = json!({"name":label,"reference":label,"value":item["value"],"library_id":null,"placement":placement,
        "members":[],"pins":[],"placement_envelope":null,"edit_state":"original"});
    store.append(Section::Footprint,source,"",row)
}

fn link_pin(store: &mut Store<'_>, owner: Uuid, id: Uuid, number: &str, owners: &mut BTreeMap<Uuid,Uuid>) -> Result<()>
{
    if owners.get(&id).is_some_and(|previous| *previous != owner)
    {
        return Err(Error::Conflict("원문 핀이 다른 풋프린트의 패드를 가리킵니다."));
    }
    let row = store.row(Section::Footprint,owner)?;
    let members = row["members"].as_array_mut().ok_or(BAD_REPORT)?;
    let member = json!({"collection":"geometry","id":id});
    if !members.contains(&member)
    {
        members.push(member);
        owners.insert(id,owner);
    }
    let id = json!(id);
    let pins = row["pins"].as_array_mut().ok_or(BAD_REPORT)?;
    if pins.iter().any(|pin| pin["number"] != number && rows(&pin["pad_ids"]).is_ok_and(|ids| ids.contains(&id)))
    {
        return Err(Error::Conflict("기존 핀 번호와 원문 핀 번호가 다릅니다."));
    }
    if let Some(pin) = pins.iter_mut().find(|pin| pin["number"] == number)
    {
        let ids = pin["pad_ids"].as_array_mut().ok_or(BAD_REPORT)?;
        if !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    else
    {
        pins.push(json!({"number":number,"pad_ids":[id],"hole_id":null}));
    }
    Ok(())
}

fn same_center(document: &Value, saved: &Value, center: Point) -> bool
{
    stored_point(document,saved).is_ok_and(|point| distance(point,center) <= POSITION_TOLERANCE_MM)
}

fn angle_difference(a: f64, b: f64, period: f64) -> f64
{
    let half = period/2.0;
    ((a-b+half).rem_euclid(period)-half).abs()
}
