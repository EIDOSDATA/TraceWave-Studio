//! @brief 명시한 적층과 재료를 프로젝트 개정에 고정해 채택 미리보기를 생성한다.

use super::{COLLECTIONS, Error, PROFILE, Project, Result, Value, bounded, canonical_bytes, json, layer_view, list, replace_selection, selection_payload, sha256};
use super::{evidence, layers, materials, placement, preflight};
use crate::catalog::{Catalog, stackup_source};
use crate::canonical::catalog_bytes;
use crate::canonical_hash;
use std::collections::BTreeMap;
use uuid::Uuid;

const MAX_DOCUMENT: usize = 24 * 1024 * 1024;

pub(crate) struct PreparedSelection
{
    pub preview: Value,
    pub document: Value,
    surfaces_mm: BTreeMap<Uuid, [Option<f64>; 2]>,
}

impl Project
{
    /// @brief 현재 PCB 개정의 명시적 재료와 적층 후보를 조회 전용으로 작성한다.
    pub fn pcb_selection_preview(&self, input: &Value, catalog: &Catalog) -> Result<Value>
    {
        Ok(self.prepare_pcb_selection(input, catalog)?.preview)
    }

    /// @brief 공개 미리보기와 해시는 그대로 두고, 같은 후보에서 판정한 시작·끝 접면 높이를 데스크톱에 함께 반환한다.
    pub fn desktop_pcb_selection_preview(&self, input: &Value, catalog: &Catalog)
        -> Result<(Value, BTreeMap<Uuid, [Option<f64>; 2]>)>
    {
        let prepared = self.prepare_pcb_selection(input, catalog)?;
        Ok((prepared.preview, prepared.surfaces_mm))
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
        if !list(&document["connections"])?.is_empty() || list(&document["targets"])?.iter().any(|item| item.get("constraints").is_some())
            || document["extensions"].get("rfad.physical_setup").is_some() || document.get("pcb").is_some()
            || (!document["board"].is_null() && document["board"]["outline"]["kind"] != "rectangle")
        {
            return Err(Error::Unsupported("현재 적층 검토는 직사각 기판의 기본 도체·비아·급전 모델을 지원합니다."));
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
        let explicit_catalog = spec.get("catalog_id").map(|id| text(id, 256)).transpose()?;
        let source = if spec["source"].is_null() {None} else {Some(stackup_source(&spec["source"])?)};
        if source.zip(explicit_catalog).is_some_and(|(source, explicit)| source.catalog != explicit)
        {
            return Err(Error::Conflict("적층과 재료는 같은 카탈로그 개정에서 선택해야 합니다."));
        }
        let catalog_id = source.map(|source| source.catalog).or(explicit_catalog);
        let mut reader = catalog_id.map(|id| catalog.selection_reader(id)).transpose()?;
        let draft = match (&mut reader, source)
        {
            (Some(reader), Some(source)) => Some(reader.stackup_draft(source)?),
            _ => None,
        };
        let mut selected = materials::build_materials(&document, spec, selection_id, reader.as_mut())?;
        let layers = layers::assemble(&document, spec, draft.as_ref(), &mut selected, selection_id)?;
        let (ports, updated_ports) = placement::update_ports(&document, spec.get("port_updates"), &mut selected.decisions)?;
        if let Some(draft) = &draft
        {
            for issue in list(&draft["issues"])?
            {
                let mut issue = issue.clone();
                if spec.get("layers").is_some() && issue["severity"] == "blocker"
                {
                    issue["severity"] = json!("warning");
                    issue["resolution"] = json!("explicit_user_layout");
                }
                selected.issues.push(issue);
            }
            if layers.is_empty()
            {
                selected.issues.push(json!({"code":"layer_layout_required","severity":"blocker",
                    "message":"자동 변환할 전체 층 구성이 없습니다. layers와 layout_reason을 명시하십시오."}));
            }
        }
        let mut candidate = document.clone();
        candidate["schema_version"] = json!("rfad.project/0.6");
        candidate["stackup"] = json!(layers);
        candidate["materials"] = json!(selected.materials);
        candidate["ports"] = json!(ports);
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
        let mut moved = Vec::new();
        let mut surfaces_mm = BTreeMap::new();
        let input_checks = if candidate["board"].is_null() && !layers.is_empty()
        {
            selected.issues.push(json!({"code":"E_SCHEMA","severity":"blocker","message":"적층, 패턴과 포트를 저장하려면 기판이 필요합니다.",
                "details":{"field_path":"board"}}));
            Value::Null
        }
        else
        {
            let (moved_layers, valid_references) = placement::review(
                &document, &candidate, &updated_ports, &mut selected.issues, &mut surfaces_mm,
            )?;
            moved = moved_layers;
            if valid_references {preflight::checks(&candidate)?} else {Value::Null}
        };
        if size > MAX_DOCUMENT
        {
            selected.issues.push(json!({"code":"E_RESOURCE","severity":"blocker",
                "message":"출처를 포함한 프로젝트가 512 KiB를 초과합니다. 선택 범위를 줄이십시오."}));
        }
        let layer_rows = layers.iter().map(|layer| layer_view(&candidate, layer)).collect::<Result<Vec<_>>>()?;
        let total = total_thickness_mm(&layers);
        if let (Some(nominal), Some(modeled)) = (draft.as_ref().and_then(|draft| draft["nominal_thickness_mm"].as_f64()), total)
        {
            selected.issues.push(json!({"code":"nominal_thickness_scope_requires_review","severity":"warning","nominal_mm":nominal,
                "modeled_mm":modeled,"difference_mm":modeled-nominal,
                "message":"공칭 두께와 모델 층 합계의 포함 범위/공차는 별도로 확인해야 합니다. 차이를 층에 자동 배분하지 않습니다."}));
        }
        let preview = bounded(json!({"profile":PROFILE,"project_id":self.id(),"expected_revision":revision,"selection_id":selection_id,
            "preview_hash":preview_hash,"can_apply":!selected.issues.iter().any(|issue| issue["severity"]=="blocker"),"readiness":"not_assessed",
            "candidate":editable,"candidate_layers":layer_rows,"changes":changes(&document,&candidate,&moved)?,"source_draft":draft,
            "catalog":selected_catalog,"decisions":selected.decisions,"evidence_ids":sources.iter().map(|row| &row["id"]).collect::<Vec<_>>(),
            "retained_selections":retained,"issues":selected.issues,"input_checks":input_checks,
            "size":{"document_bytes":size,"document_limit_bytes":MAX_DOCUMENT},"modeled_total_thickness_mm":total}))?;
        Ok(PreparedSelection { preview, document: candidate, surfaces_mm })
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

fn changes(before: &Value, after: &Value, moved: &[Uuid]) -> Result<Value>
{
    let mut changes = json!({"moved_layers":moved,"board_preserved":true,"geometry_preserved":true,"nets_preserved":true});
    for collection in COLLECTIONS
    {
        let indexed = |document: &Value| -> Result<BTreeMap<Uuid, Value>> {
            list(&document[collection])?.iter().map(|value| Ok((uuid(&value["id"])?, value.clone()))).collect()
        };
        let old = indexed(before)?;
        let new = indexed(after)?;
        changes[collection] = json!({
            "added":new.keys().filter(|key| !old.contains_key(key)).collect::<Vec<_>>(),
            "removed":old.keys().filter(|key| !new.contains_key(key)).collect::<Vec<_>>(),
            "changed":new.iter().filter_map(|(id, value)| old.get(id).filter(|previous| *previous != value).map(|_| id)).collect::<Vec<_>>(),
        });
    }
    Ok(changes)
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
