//! @brief 저장된 PCB 채택 시점의 출처와 이후 편집의 차이를 조회한다.

use crate::canonical::{catalog_bytes, sha256};
use crate::{Error, Project, Result, canonical_bytes};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

mod preview;
mod materials;
pub(crate) use materials::TOTAL_TAN_DELTA_MODEL;
mod layers;
mod evidence;
mod placement;
mod preflight;

const PROFILE: &str = "rfad.pcb-selection/0.1";
const POOL: &str = "rfad.pcb-selection/0.2";
const KEY: &str = "rfad.pcb-selection";
const MAX_REPLY: usize = 384 * 1024;
const COLLECTIONS: [&str; 3] = ["materials", "stackup", "ports"];

/// @brief 저장 원본을 공개 PCB 적층 명령의 전체 값으로 투영한다.
pub(crate) fn selection_payload(document: &Value) -> Value
{
    json!({"materials":document["materials"],"stackup":document["stackup"],"ports":document["ports"],
        "selection":document["extensions"][KEY]})
}

pub(crate) fn replace_selection(document: &mut Value, selection: &Value) -> Result<()>
{
    let extensions = document["extensions"].as_object_mut().ok_or(Error::Schema("PCB 원본에 확장 객체가 필요합니다."))?;
    if selection.is_null()
    {
        extensions.remove(KEY);
    }
    else
    {
        extensions.insert(KEY.to_owned(), selection.clone());
    }
    Ok(())
}

/// @brief PCB 적층 명령이 바꾼 개체와 출처 선택 주체를 공개 순서대로 수집한다.
pub(crate) fn selection_changed_ids(project: Uuid, before: &Value, after: &Value) -> Result<Vec<Uuid>>
{
    let mut changed = Vec::new();
    for collection in COLLECTIONS
    {
        let by_id = |payload: &Value| -> Result<BTreeMap<Uuid, Value>> {
            list(&payload[collection])?.iter().map(|item| Ok((preview::uuid(&item["id"])?, item.clone()))).collect()
        };
        let before = by_id(before)?;
        let after = by_id(after)?;
        let ids: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
        changed.extend(ids.into_iter().filter(|id| before.get(id) != after.get(id)));
    }
    if before["selection"] != after["selection"]
    {
        changed.push(project);
    }
    Ok(changed)
}

impl Project
{
    /// @brief 현재 개정의 적층과 급전 표시값 및 과거 선택 요약을 반환한다.
    pub fn pcb_selection_context(&self) -> Result<Value>
    {
        let document = self.read_revision(self.head())?;
        let selection = selection(&document)?;
        let mut layers = list(&document["stackup"])?.iter().collect::<Vec<_>>();
        layers.sort_by_key(|layer| layer["order"].as_i64());
        let layers: Vec<_> = layers.into_iter().map(|layer| layer_view(&document, layer)).collect::<Result<_>>()?;
        let ports: Vec<_> = list(&document["ports"])?.iter().map(|port| port_view(&document, port)).collect::<Result<_>>()?;
        let materials: Vec<_> = list(&document["materials"])?.iter()
            .map(|material| json!({"id":material["id"],"name":material["name"]})).collect();
        let board = &document["board"];
        let board = (!board.is_null()).then(|| json!({"kind":board["outline"]["kind"]}));
        let summary = selection.map(|selected| json!({
            "id":selected["id"],"catalog":selected["catalog"],
            "history_count":selected["history"].as_array().map_or(0, Vec::len),
        }));
        bounded(json!({"profile":PROFILE,"project_id":self.id(),"revision_id":self.head(),
            "materials":materials,"layers":layers,"ports":ports,"selection":summary,"board":board}))
    }

    /// @brief 카탈로그를 열지 않고 저장된 채택 원문과 현재 사용자 편집값을 함께 반환한다.
    pub fn pcb_selection(&self) -> Result<Value>
    {
        let document = self.read_revision(self.head())?;
        let selected = selection(&document)?;
        let mut changes = Vec::new();
        let mut modified = false;
        if let Some(selected) = selected
        {
            let original = selected["applied_state_sha256"].as_str()
                .ok_or(Error::Integrity("채택 당시 상태 해시가 없습니다."))?;
            if original.len() != 64 || !original.bytes().all(|ch| ch.is_ascii_digit() || matches!(ch, b'a'..=b'f'))
            {
                return Err(Error::Integrity("채택 당시 상태 해시가 올바르지 않습니다."));
            }
            let mut source = b"rfad.pcb-selection.applied/0.1\n".to_vec();
            source.extend(canonical_bytes(&json!({"materials":document["materials"],"stackup":document["stackup"],"ports":document["ports"]}))?);
            modified = sha256(&source) != original;
            for decision in list(&selected["decisions"])?
            {
                let target = &decision["target"];
                let collection = target["collection"].as_str().filter(|field| matches!(*field, "materials" | "stackup" | "ports"))
                    .ok_or(Error::Schema("알 수 없는 PCB 채택 개체 종류입니다."))?;
                let field = target["field"].as_str().ok_or(Error::Schema("채택한 PCB 필드 이름이 필요합니다."))?;
                let original = decision["value_json"].as_str().ok_or(Error::Integrity("채택 당시 값의 JSON 원문이 없습니다."))?;
                let current = list(&document[collection])?.iter().find(|item| item["id"] == target["id"]);
                let current = field.split('.').fold(current, |value, part| value.and_then(|item| item.get(part)));
                let current_bytes = current.map(canonical_bytes).transpose()?;
                if current_bytes.as_deref() != Some(original.as_bytes())
                {
                    changes.push(json!({"target":target,"exists":current.is_some(),"current_value":current,"selected_value_json":original}));
                }
            }
        }
        bounded(json!({"profile":PROFILE,"project_id":self.id(),"revision_id":self.head(),
            "selection":selected,"modified_since_selection":modified,"changed_selected_fields":changes,"readiness":"not_assessed"}))
    }
}

/// @brief 저장 급전의 PCB 채택 이유와 현재 값의 일치 여부를 출처 화면에 제공한다.
pub(crate) fn port_adoption_evidence(document: &Value, port: &Value) -> Result<Vec<Value>>
{
    let Some(selected) = selection(document)? else
    {
        return Ok(Vec::new());
    };
    let history = selected.get("history").map_or(Ok(&[][..]), list)?;
    let mut evidence = Vec::new();
    for record in std::iter::once(selected).chain(history)
    {
        for decision in list(&record["decisions"])?
        {
            let target = &decision["target"];
            if target["collection"] != "ports" || target["id"] != port["id"]
            {
                continue;
            }

            let field = target["field"].as_str().ok_or(Error::Integrity("PCB 채택의 급전 필드가 없습니다."))?;
            let original = decision["value_json"].as_str().ok_or(Error::Integrity("PCB 채택 당시의 급전 값이 없습니다."))?;
            let current = field.split('.').try_fold(port, |item, part| item.get(part));
            let encoded = current.map(catalog_bytes).transpose()?;
            evidence.push(json!({"selection_id":record["id"],"field":field,"basis":decision["basis"],
                "reason":decision["reason"],"evidence_id":decision["evidence_id"],"pointer":decision["source_pointer"],
                "matches_current":encoded.as_deref() == Some(original.as_bytes())}));
        }
    }
    Ok(evidence)
}

fn layer_view(document: &Value, layer: &Value) -> Result<Value>
{
    let bound = ["thickness", "z_min"].iter().any(|name| layer[*name].get("parameter_id").is_some());
    Ok(json!({"id":layer["id"],"name":layer["name"],"role":layer["role"],"order":layer["order"],
        "material_id":layer["material_id"],"thickness_mm":length_mm(document, &layer["thickness"])?,
        "z_min_mm":length_mm(document, &layer["z_min"])?,
        "parameter_bound":bound}))
}

/// @brief PCB 선택 표시에는 원문 단위의 SI 배율로 되돌린 수치를 사용한다.
fn length_mm(document: &Value, value: &Value) -> Result<Option<f64>>
{
    let display = placement::scalar(document, value, "length")?.map(|si| si / 0.001);
    if display.is_some_and(|value| value.abs() > 1e9)
    {
        return Err(Error::Schema("기판 설정의 mm 표시 범위를 넘는 치수입니다."));
    }
    Ok(display)
}

fn port_view(document: &Value, port: &Value) -> Result<Value>
{
    let mut item = json!({"id":port["id"],"name":port["name"],"start_mm":null,"stop_mm":null,"parameter_bound":false});
    if let Some(box_) = port.get("excitation_box").filter(|value| !value.is_null())
    {
        for (key, output) in [("start", "start_mm"), ("stop", "stop_mm")]
        {
            let coordinates = list(&box_[key])?;
            if coordinates.len() != 3
            {
                return Err(Error::Geometry("급전 끝점에는 길이 수량 세 개가 필요합니다."));
            }
            let values = coordinates.iter().map(|value| length_mm(document, value)).collect::<Result<Vec<_>>>()?;
            item[output] = json!(values);
            if coordinates.iter().any(|value| value.get("parameter_id").is_some())
            {
                item["parameter_bound"] = json!(true);
            }
        }
    }
    Ok(item)
}

fn selection(document: &Value) -> Result<Option<&Value>>
{
    let selected = document["extensions"].get(KEY);
    if let Some(value) = selected
    {
        if value["schema"] != PROFILE && value["schema"] != POOL
        {
            return Err(Error::Version("지원하지 않는 PCB 채택 기록 형식입니다."));
        }
    }
    Ok(selected)
}

fn list(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("PCB 채택을 읽으려면 개체 목록이 필요합니다."))
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_REPLY
    {
        return Err(Error::Resource("PCB 채택 응답 크기가 허용 범위를 초과했습니다."));
    }
    Ok(value)
}
