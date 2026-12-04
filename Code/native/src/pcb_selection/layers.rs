//! @brief CAD와 해석 원본의 층 ID를 유지하며 지정한 적층 후보를 구성한다.

use super::{Error, Result, Value, json, list};
use super::materials::MaterialSelection;
use super::preview::{decision, number, quantity, strict, text, uuid};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) fn assemble(document: &Value, specification: &Value, draft: Option<&Value>, selected: &mut MaterialSelection,
    selection_id: Uuid) -> Result<Vec<Value>>
{
    let existing = list(&document["stackup"])?;
    let mut layers = Vec::new();
    let mut keys = Vec::new();
    let explicit = specification.get("layers");
    let candidates = explicit.or(draft.map(|draft| &draft["layers"]));
    let mapping = specification["layer_ids"].as_object();
    let overrides = specification["thickness_overrides"].as_object();
    if let Some(candidates) = candidates
    {
        let manual_reason = explicit.map(|_| text(&specification["layout_reason"], 1024)).transpose()?;
        let candidates = list(candidates)?;
        if explicit.is_some() && !(1..=32).contains(&candidates.len())
        {
            return Err(Error::Resource("직접 정의한 적층은 1~32개 층이어야 합니다."));
        }
        let original: BTreeMap<_, _> = existing.iter().map(|layer| Ok((uuid(&layer["id"])?, layer))).collect::<Result<_>>()?;
        let origin = specification.get("z_origin_mm").map_or(Ok(Some(0.0)), |value| number(value, false, false))?;
        let mut z = origin.map(|value| value * 0.001);
        let mut unique_ids = BTreeSet::new();
        for (order, candidate) in candidates.iter().enumerate()
        {
            if explicit.is_some()
            {
                strict(candidate, &["key", "name", "role", "thickness_mm"], &[])?;
            }
            let key = text(&candidate["key"], 128)?;
            let role = text(&candidate["role"], 32)?;
            if !matches!(role, "conductor" | "dielectric" | "coating" | "adhesive" | "air")
            {
                return Err(Error::Unsupported("적층에서 지원하지 않는 층 역할입니다."));
            }
            let mapped = mapping.and_then(|values| values.get(key));
            let id = mapped.map_or_else(|| Ok(Uuid::new_v5(&selection_id, format!("layer:{key}").as_bytes())), uuid)?;
            let prior = original.get(&id).copied();
            if keys.contains(&key) || !unique_ids.insert(id) || (mapped.is_some() && prior.is_none_or(|layer| layer["role"] != role))
            {
                return Err(Error::Schema("기존 층 ID와 역할 또는 새 선택 키가 일치하지 않습니다."));
            }
            if mapped.is_none() && prior.is_some()
            {
                return Err(Error::Conflict("새 층 ID가 이미 사용됐습니다."));
            }
            let declared = number(&candidate["thickness_mm"], true, true)?;
            let evidence = candidate["thickness_evidence_id"].as_str();
            let pointer = candidate["thickness_source_pointer"].as_str();
            let published = explicit.is_none() && candidate["status"] == "source_value";
            let (thickness, thickness_reason, basis, status) = if let Some(value) = overrides.and_then(|values| values.get(key))
            {
                strict(value, &["value_mm", "reason"], &[])?;
                (number(&value["value_mm"], true, true)?, text(&value["reason"], 1024)?, "user_override", "user_entered")
            }
            else
            {
                (declared, manual_reason.map_or_else(|| text(&candidate["thickness_basis"],1024), Ok)?,
                    if published {"published"} else {"user_assumption"},if published {"source_default"} else {"user_entered"})
            };
            let thickness_si = thickness.map(|value| value * 0.001);
            if thickness_si.is_some_and(|height| height <= 0.0 || z.is_some_and(|bottom| bottom + height <= bottom))
            {
                return Err(Error::Schema("층의 두께와 상부 위치를 SI에서 표현할 수 없습니다."));
            }
            let thickness = quantity(thickness_si, "length", "mm", status, evidence);
            let elevation = quantity(z, "length", "mm", "user_entered", None);
            selected.decisions.push(decision("stackup", id, "thickness", &thickness,
                if thickness_si.is_some() {basis} else {"missing"}, thickness_reason, [evidence,pointer])?);
            selected.decisions.push(decision("stackup", id, "z_min", &elevation, if z.is_some() {"user_assumption"} else {"missing"},
                "명시한 아래쪽 원점과 아래 층 두께의 누적 합. 미정 두께 이후 위치는 미정.", [None,None])?);
            layers.push(json!({"id":id,"name":text(&candidate["name"],256)?,"role":role,"order":order,
                "thickness":thickness,"z_min":elevation,"material_id":prior.map(|layer| &layer["material_id"])}));
            keys.push(key);
            z = z.zip(thickness_si).map(|(lower, thickness)| lower + thickness);
            if z.is_some_and(|value| !value.is_finite())
            {
                return Err(Error::Schema("적층 높이 누적 범위를 초과했습니다."));
            }
        }
        for installed in [mapping, overrides].into_iter().flatten()
        {
            if installed.keys().any(|key| !keys.contains(&key.as_str()))
            {
                return Err(Error::Schema("현재 적층에 없는 층 키가 대응에 있습니다."));
            }
        }
    }
    else
    {
        if specification.get("z_origin_mm").is_some() || [mapping, overrides].into_iter().flatten().any(|values| !values.is_empty())
        {
            return Err(Error::Schema("층의 두께 또는 원점을 바꾸려면 전체 층을 지정하십시오."));
        }
        layers = existing.to_vec();
        keys = existing.iter().map(|layer| text(&layer["id"],36)).collect::<Result<_>>()?;
    }
    let assignments = specification["material_assignments"].as_object();
    if assignments.is_some_and(|values| values.keys().any(|key| !keys.contains(&key.as_str())))
    {
        return Err(Error::Schema("재료를 지정한 층 키가 없습니다."));
    }
    for (key, layer) in keys.into_iter().zip(&mut layers)
    {
        let previous = layer["material_id"].clone();
        if let Some(target) = assignments.and_then(|values| values.get(key))
        {
            layer["material_id"] = if target.is_null()
            {
                Value::Null
            }
            else
            {
                let name = text(target, 256)?;
                let id = selected.keys.get(name).map_or_else(|| uuid(target), |id| Ok(*id))?;
                if !selected.materials.iter().any(|material| material["id"] == json!(id))
                {
                    return Err(Error::Schema("층에 지정한 재료 ID가 없습니다."));
                }
                json!(id)
            };
        }
        let current = &layer["material_id"];
        if candidates.is_some() || *current != previous
        {
            let (basis, reason) = if candidates.is_some()
            {
                ("user_assumption", "층별 재료를 명시적으로 대응함")
            }
            else
            {
                ("user_override", "기존 층의 재료를 명시적으로 선택함")
            };
            selected.decisions.push(decision("stackup", uuid(&layer["id"])?, "material_id", current,
                if current.is_null() {"missing"} else {basis}, reason, [None,None])?);
        }
    }
    Ok(layers)
}
