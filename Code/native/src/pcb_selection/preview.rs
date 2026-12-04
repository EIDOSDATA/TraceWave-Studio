//! @brief 명시한 적층과 재료를 프로젝트 개정에 고정해 채택 미리보기를 생성한다.

use super::{COLLECTIONS, Error, PROFILE, Project, Result, Value, bounded, canonical_bytes, json, layer_view, list, replace_selection, selection_payload, sha256};
use super::{evidence, layers, materials};
use crate::catalog::Catalog;
use crate::canonical::catalog_bytes;
use crate::canonical_hash;
use std::collections::BTreeMap;
use uuid::Uuid;

const MAX_DOCUMENT: usize = 24 * 1024 * 1024;

pub(crate) struct PreparedSelection
{
    pub preview: Value,
    pub document: Value,
}

impl Project
{
    /// @brief 현재 PCB 개정의 명시적 재료와 적층 후보를 조회 전용으로 작성한다.
    pub(crate) fn pcb_selection_preview(&self, input: &Value, catalog: &Catalog) -> Result<Value>
    {
        Ok(self.prepare_pcb_selection(input, catalog)?.preview)
    }

    /// @brief 미리보기와 원자 적용이 같은 후보와 해시를 사용하게 한다.
    pub(crate) fn prepare_pcb_selection(&self, input: &Value, catalog: &Catalog) -> Result<PreparedSelection>
    {
        strict(input, &["expected_revision", "selection_id", "specification"], &[])?;
        let revision = uuid(&input["expected_revision"])?;
        let selection_id = uuid(&input["selection_id"])?;
        if revision != self.head()
        {
            return Err(Error::Conflict("PCB 선택의 기준 개정이 현재 개정과 다릅니다."));
        }
        let document = self.read_revision(revision)?;
        let spec = &input["specification"];
        strict(spec, &["source", "materials"], &["layers", "layout_reason", "thickness_overrides", "material_assignments",
            "layer_ids", "material_ids", "z_origin_mm", "notes", "port_updates", "catalog_id"])?;
        if !spec["source"].is_null() || spec.get("port_updates").is_some_and(|value| !value.as_array().is_some_and(Vec::is_empty))
        {
            return Err(Error::Unsupported("현재 미리보기에는 명시적 적층과 선택된 재료 관측을 지정하십시오."));
        }
        if !list(&document["geometry"])?.is_empty() || !list(&document["ports"])?.is_empty()
            || !list(&document["connections"])?.is_empty() || list(&document["targets"])?.iter().any(|item| item.get("constraints").is_some())
            || document["extensions"].get("rfad.physical_setup").is_some() || document.get("pcb").is_some()
            || (!document["board"].is_null() && document["board"]["outline"]["kind"] != "rectangle")
        {
            return Err(Error::Unsupported("현재 미리보기는 형상·급전 배치 전 직사각 기판의 적층과 재료를 지원합니다."));
        }
        for field in ["thickness_overrides", "material_assignments", "layer_ids", "material_ids"]
        {
            if spec.get(field).is_some_and(|value| value.as_object().is_none_or(|items| items.len() > 32))
            {
                return Err(Error::Schema("층과 재료 대응은 최대 32개 항목의 객체가 필요합니다."));
            }
        }
        let mut notes = spec.get("notes").map_or(Ok(Vec::new()), |value| {
            let values = list(value)?;
            if values.len() > 16
            {
                return Err(Error::Schema("선택 설명은 최대 16개입니다."));
            }
            values.iter().map(|value| text(value, 1024)).collect::<Result<Vec<_>>>()
        })?;
        if spec.get("layers").is_some()
        {
            notes.push(text(&spec["layout_reason"], 1024)?);
        }
        let catalog_id = spec.get("catalog_id").map(|id| text(id, 256)).transpose()?;
        let mut reader = catalog_id.map(|id| catalog.selection_reader(id)).transpose()?;
        let mut selected = materials::build_materials(&document, spec, selection_id, reader.as_mut())?;
        let layers = layers::assemble(&document, spec, &mut selected, selection_id)?;
        let mut candidate = document.clone();
        candidate["schema_version"] = json!("rfad.project/0.6");
        candidate["stackup"] = json!(layers);
        candidate["materials"] = json!(selected.materials);
        let editable = json!({"materials":candidate["materials"],"stackup":candidate["stackup"],"ports":candidate["ports"]});
        let mut state_bytes = b"rfad.pcb-selection.applied/0.1\n".to_vec();
        state_bytes.extend(canonical_bytes(&editable)?);
        let sources = reader.as_ref().map_or(&[][..], |reader| reader.evidence());
        let selected_catalog = reader.as_ref().map(|reader| reader.catalog());
        let current = json!({"schema":PROFILE,"id":selection_id,"catalog":selected_catalog,"evidence":sources,
            "decisions":selected.decisions,"applied_state_sha256":sha256(&state_bytes),"notes":notes});
        let (selection, retained) = evidence::retain(&document, &editable, current)?;
        replace_selection(&mut candidate, &selection)?;
        let payload = selection_payload(&candidate);
        let preview_hash = canonical_hash(&json!({"project_id":self.id(),"expected_revision":revision,"selection_id":selection_id,
            "specification":spec,"payload":payload}))?;
        let size = canonical_bytes(&candidate)?.len();
        if size > MAX_DOCUMENT
        {
            selected.issues.push(json!({"code":"E_RESOURCE","severity":"blocker",
                "message":"출처를 포함한 프로젝트가 512 KiB를 초과합니다. 선택 범위를 줄이십시오."}));
        }
        let input_checks = if candidate["board"].is_null() && !layers.is_empty()
        {
            selected.issues.push(json!({"code":"E_SCHEMA","severity":"blocker","message":"적층, 패턴과 포트를 저장하려면 기판이 필요합니다.",
                "details":{"field_path":"board"}}));
            Value::Null
        }
        else
        {
            preflight(&candidate, &layers)?
        };
        let layer_rows = layers.iter().map(|layer| layer_view(&candidate, layer)).collect::<Result<Vec<_>>>()?;
        let total = total_thickness_mm(&layers);
        let preview = bounded(json!({"profile":PROFILE,"project_id":self.id(),"expected_revision":revision,"selection_id":selection_id,
            "preview_hash":preview_hash,"can_apply":!selected.issues.iter().any(|issue| issue["severity"]=="blocker"),"readiness":"not_assessed",
            "candidate":editable,"candidate_layers":layer_rows,"changes":changes(&document,&candidate)?,"source_draft":null,
            "catalog":selected_catalog,"decisions":selected.decisions,"evidence_ids":sources.iter().map(|row| &row["id"]).collect::<Vec<_>>(),
            "retained_selections":retained,"issues":selected.issues,"input_checks":input_checks,
            "size":{"document_bytes":size,"document_limit_bytes":MAX_DOCUMENT},"modeled_total_thickness_mm":total}))?;
        Ok(PreparedSelection {preview,document:candidate})
    }
}

/// @brief 층 두께 합의 반올림 잔차를 보관하고 마지막에 표시 단위로 변환한다.
fn total_thickness_mm(layers: &[Value]) -> Option<f64>
{
    if layers.is_empty()
    {
        return None;
    }
    let mut high = 0.0_f64;
    let mut low = 0.0_f64;
    for layer in layers
    {
        let value = layer["thickness"]["value_si"].as_f64()?;
        let sum = high + value;
        low += if high.abs() >= value.abs() {(high - sum) + value} else {(value - sum) + high};
        high = sum;
    }
    Some((high + low) * 1000.0)
}

fn changes(before: &Value, after: &Value) -> Result<Value>
{
    let mut changes = json!({"moved_layers":[],"board_preserved":true,"geometry_preserved":true,"nets_preserved":true});
    for collection in COLLECTIONS
    {
        let indexed = |document: &Value| -> Result<BTreeMap<Uuid, Value>> {
            list(&document[collection])?.iter().map(|value| Ok((uuid(&value["id"])?, value.clone()))).collect()
        };
        let old = indexed(before)?;
        let new = indexed(after)?;
        if collection == "stackup"
        {
            let mut moved = Vec::new();
            for (id, existing) in &old
            {
                if let Some(updated) = new.get(id)
                {
                    for field in ["z_min", "thickness"]
                    {
                        let left = crate::inspection::length_mm(before, &existing[field])?;
                        let right = crate::inspection::length_mm(after, &updated[field])?;
                        let same = match (left, right)
                        {
                            (Some(left), Some(right)) => (left-right).abs() <= (1e-12 * left.abs().max(right.abs())).max(1e-9),
                            _ => left == right,
                        };
                        if !same
                        {
                            moved.push(id);
                            break;
                        }
                    }
                }
            }
            changes["moved_layers"] = json!(moved);
        }
        changes[collection] = json!({
            "added":new.keys().filter(|key| !old.contains_key(key)).collect::<Vec<_>>(),
            "removed":old.keys().filter(|key| !new.contains_key(key)).collect::<Vec<_>>(),
            "changed":new.iter().filter_map(|(id, value)| old.get(id).filter(|previous| *previous != value).map(|_| id)).collect::<Vec<_>>(),
        });
    }
    Ok(changes)
}

fn preflight(document: &Value, layers: &[Value]) -> Result<Value>
{
    let mut geometry = Vec::new();
    if document["board"].is_null()
    {
        geometry.push(diagnostic("E_GEOMETRY", "board", "기판 형상이 필요합니다."));
    }
    else
    {
        for field in ["width", "height"]
        {
            let value = crate::inspection::length_mm(document, &document["board"]["outline"][field])?;
            if value.is_none()
            {
                geometry.push(required("E_SCHEMA", &format!("board.outline.{field}")));
            }
        }
    }
    geometry.push(diagnostic("E_GEOMETRY", "geometry", "목적에 포함할 도체 패턴이 필요합니다."));
    let mut step = geometry.clone();
    if layers.is_empty()
    {
        step.push(diagnostic("E_GEOMETRY", "stackup", "물리 적층이 필요합니다."));
    }
    for layer in layers
    {
        let id = uuid(&layer["id"])?;
        for field in ["z_min", "thickness"]
        {
            if crate::inspection::length_mm(document, &layer[field])?.is_none()
            {
                step.push(required("E_SCHEMA", &format!("stackup.{id}.{field}")));
            }
        }
    }
    let mut em = step.clone();
    let mut roles = BTreeMap::new();
    for layer in layers
    {
        if layer["material_id"].is_null()
        {
            em.push(diagnostic("E_MATERIAL_UNKNOWN", &format!("stackup.{}.material_id", uuid(&layer["id"])?),
                "층에 명시적 물성 모델이 필요합니다."));
        }
        else
        {
            let flags = roles.entry(uuid(&layer["material_id"])?).or_insert([false, false]);
            flags[usize::from(layer["role"] == "conductor")] = true;
        }
    }
    let materials = list(&document["materials"])?;
    for (id, [dielectric, conductor]) in roles
    {
        let material = materials.iter().find(|material| material["id"] == json!(id)).ok_or(Error::Schema("층에 지정한 재료가 없습니다."))?;
        let total_loss = material["model"] == materials::TOTAL_TAN_DELTA_MODEL;
        if total_loss && conductor
        {
            em.push(diagnostic("E_UNSUPPORTED", &format!("materials.{id}.model"), "총 손실 탄젠트 모델은 유전체 전용이며 도체에 사용할 수 없습니다."));
            continue;
        }
        for (field, consumes) in [("conductivity", !total_loss), ("epsilon_r", dielectric), ("tan_delta", dielectric)]
        {
            if consumes && scalar_absent(document, &material[field])
            {
                em.push(required("E_MATERIAL_UNKNOWN", &format!("materials.{id}.{field}")));
            }
        }
        for field in ["min", "max"]
        {
            if scalar_absent(document, &material["validity_hz"][field])
            {
                em.push(required("E_MATERIAL_RANGE", &format!("materials.{id}.validity_hz.{field}")));
            }
        }
    }
    em.push(diagnostic("E_PORT", "ports", "단일 급전 포트가 필요합니다."));
    let summary = |rows: &[Value]| json!({"input_status":if rows.is_empty() {"valid"} else {"incomplete"},
        "diagnostic_count":rows.len(),"diagnostics":&rows[..rows.len().min(16)],"diagnostics_truncated":rows.len()>16});
    Ok(json!({"geometry":summary(&geometry),"step":summary(&step),"em":summary(&em),"solver_ready":false}))
}

fn scalar_absent(document: &Value, item: &Value) -> bool
{
    item["parameter_id"].as_str().map_or(item, |id| &document["parameters"][id]["quantity"])["value_si"].is_null()
}

fn required(code: &str, field: &str) -> Value
{
    diagnostic(code, field, "해당 목적에 필요한 입력이 미정입니다.")
}

fn diagnostic(code: &str, field: &str, message: &str) -> Value
{
    json!({"code":code,"severity":"blocking","message_ko":message,"entity_ids":[],"field_paths":[field],
        "details":{"field_path":field},"suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],"recoverable":true})
}

pub(super) fn decision(collection: &str, id: Uuid, field: &str, value: &Value, basis: &str, reason: &str,
    [evidence, pointer]: [Option<&str>; 2]) -> Result<Value>
{
    let original = String::from_utf8(catalog_bytes(value)?).expect("정규 JSON의 UTF-8 문자열");
    Ok(json!({"target":{"collection":collection,"id":id,"field":field},"basis":basis,"evidence_id":evidence,
        "source_pointer":pointer,"value_json":original,"reason":reason}))
}

pub(super) fn quantity(value: Option<f64>, dimension: &str, unit: &str, status: &str, evidence: Option<&str>) -> Value
{
    json!({"value_si":value,"dimension":dimension,"display_unit":unit,"status":if value.is_some() {status} else {"missing"},
        "source_refs":evidence.into_iter().collect::<Vec<_>>()})
}

pub(super) fn number(value: &Value, positive: bool, nullable: bool) -> Result<Option<f64>>
{
    if nullable && value.is_null()
    {
        return Ok(None);
    }
    value.as_f64().filter(|value| value.is_finite() && (!positive || *value > 0.0)).map(Some)
        .ok_or(Error::Schema("수량에 명시적인 유한 숫자가 필요합니다."))
}

pub(super) fn text(value: &Value, length: usize) -> Result<&str>
{
    value.as_str().filter(|value| !value.trim().is_empty() && value.len() <= 4096 && !value.contains('\0') && value.chars().count() <= length)
        .ok_or(Error::Schema("길이를 제한한 이름 또는 명시적인 선택 이유가 필요합니다."))
}

pub(super) fn uuid(value: &Value) -> Result<Uuid>
{
    let text = value.as_str().ok_or(Error::Schema("PCB 선택의 정규 UUID가 필요합니다."))?;
    let id = Uuid::parse_str(text).map_err(|_| Error::Schema("PCB 선택의 정규 UUID가 필요합니다."))?;
    if id.to_string() != text
    {
        return Err(Error::Schema("PCB 선택 UUID가 정규 형식이 아닙니다."));
    }
    Ok(id)
}

pub(super) fn strict(value: &Value, required: &[&str], optional: &[&str]) -> Result<()>
{
    if !value.as_object().is_some_and(|fields| required.iter().all(|key| fields.contains_key(*key))
        && fields.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str())))
    {
        return Err(Error::Schema("PCB 후보 선택의 요청 필드가 다릅니다."));
    }
    Ok(())
}
