//! @brief 실제 openEMS 결과가 사용한 봉인 원본과 입력 객체의 출처를 공개한다.

use super::{Project, canvas_scene::labels, solver_conditions::{recorded_settings, rows}, solver_evidence_sources::{Sources,lineage}};
use crate::{Error, Result, canonical_bytes, physical_setup::identity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const METHOD: &str = "result.solver_evidence";
pub(crate) const PROFILE: &str = "rfad.result-workspace/0.1";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page
{
    Summary,
    Revision,
    Object,
    Source,
    History,
}

impl Page
{
    fn parse(input: &Value) -> Result<Self>
    {
        let (page,required): (_, &[_]) = match input.get("page").map(Value::as_str)
        {
            None | Some(Some("summary")) => (Self::Summary,&[]),
            Some(Some("revision")) => (Self::Revision,&[]),
            Some(Some("object")) => (Self::Object,&["kind","id"]),
            Some(Some("source")) => (Self::Source,&["kind","id","source_index"]),
            Some(Some("history")) => (Self::History,&["kind","id","offset"]),
            _ => return Err(Error::Schema("해석 출처 조회의 대상이나 항목이 올바르지 않습니다.")),
        };
        if !input.as_object().is_some_and(|input| input.contains_key("artifact_id")
            && required.iter().all(|key| input.contains_key(*key))
            && input.keys().all(|key| matches!(key.as_str(),"artifact_id" | "page") || required.contains(&key.as_str())))
        {
            return Err(Error::Schema("해석 출처 조회의 대상이나 항목이 올바르지 않습니다."));
        }
        Ok(page)
    }

    fn name(self) -> &'static str
    {
        match self
        {
            Self::Summary => "summary",
            Self::Revision => "revision",
            Self::Object => "object",
            Self::Source => "source",
            Self::History => "history",
        }
    }
}

struct Object<'a>
{
    kind: &'static str,
    id: &'a Value,
    name: String,
    original: &'a Value,
    used: Value,
}

impl<'a> Object<'a>
{
    fn new(kind: &'static str, original: &'a Value, used: Value, names: &BTreeMap<String,String>) -> Result<Self>
    {
        let id = &original["id"];
        let name = original["name"].as_str().or_else(|| names.get(id.as_str()?).map(String::as_str))
            .ok_or(Error::Integrity("계산 입력에 해당하는 객체의 원래 이름이 없습니다."))?.to_owned();
        Ok(Self {kind,id,name,original,used})
    }
}

impl Project
{
    /// @brief 현재 상태를 바꾸지 않고 요청한 결과 소유 개정의 출처 페이지를 구성한다.
    pub(crate) fn solver_evidence(&self, input: &Value) -> Result<Value>
    {
        let page = Page::parse(input)?;
        let id = identity(&input["artifact_id"])?;
        let (reference,plan) = self.sealed_pcb_result(id)?;
        let document = &plan["source_semantics"];
        let snapshot = &plan["snapshot"];
        let case = &plan["case"];
        let mut base = json!({"artifact_id":id,"revision_id":snapshot["revision_id"],"page":page.name()});
        if page == Page::Revision
        {
            let raw = String::from_utf8(canonical_bytes(document)?)
                .map_err(|_| Error::Integrity("봉인한 설계 원문의 UTF-8이 올바르지 않습니다."))?;
            base["document_json"] = json!(raw);
            return Ok(base);
        }
        let objects = objects(document,case)?;
        if page == Page::Summary
        {
            let terminals = port_terminals(case);
            let first = terminals.first().ok_or(Error::Integrity("완료 결과의 급전 단자가 없습니다."))?;
            base["terminals"] = json!({"positive_geometry_id":first["positive_geometry_id"],"reference_geometry_id":first["reference_geometry_id"]});
            if terminals.len() > 1
            {
                base["port_terminals"] = json!(terminals);
            }
            base["name"] = document["metadata"]["name"].clone();
            base["description"] = document["metadata"]["description"].clone();
            base["current_revision_id"] = json!(self.head());
            base["snapshot"] = snapshot.clone();
            base["plan"] = reference;
            base["settings"] = recorded_settings(case).clone();
            let items: Vec<_> = objects.iter().map(|row| json!({"kind":row.kind,"id":row.id,"name":row.name})).collect();
            base["objects"] = json!(items);
            return Ok(base);
        }
        let object_id = identity(&input["id"])?;
        let entry = objects.into_iter().find(|row| *row.id == json!(object_id) && input["kind"] == row.kind)
            .ok_or(Error::MissingArtifact("선택 대상은 이 결과의 계산 입력에 없습니다."))?;
        if page == Page::History
        {
            if !matches!(entry.kind,"terminal" | "geometry")
            {
                return Err(Error::Unsupported("제조 형상과 급전 단자 도체의 편집 이력을 선택하십시오."));
            }
            let offset = index(&input["offset"],"편집 이력의 개정 위치가 범위를 벗어났습니다.")?;
            base["kind"] = json!(entry.kind);
            base["id"] = json!(object_id);
            return Ok(extend(base,self.solver_edit_history(document,object_id,offset)?));
        }
        let sources = Sources::read(document,entry.original,entry.kind)?;
        if page == Page::Source
        {
            let offset = index(&input["source_index"],"선택 입력에 기록된 출처 번호가 아닙니다.")?;
            return Ok(extend(base,sources.item(offset)?));
        }
        base["kind"] = json!(entry.kind);
        base["id"] = json!(object_id);
        base["name"] = json!(entry.name);
        base["original"] = entry.original.clone();
        base["used"] = entry.used;
        base["parameters"] = sources.parameters();
        base["sources"] = json!(sources.list());
        if matches!(entry.kind,"terminal" | "geometry")
        {
            base["geometry_lineage"] = lineage(document,&self.read_revision(self.head())?,entry.original)?;
        }
        Ok(base)
    }
}

fn extend(mut base: Value, info: Value) -> Value
{
    if let (Some(base),Some(info)) = (base.as_object_mut(),info.as_object())
    {
        base.extend(info.clone());
    }
    base
}

fn index(raw: &Value, message: &'static str) -> Result<usize>
{
    raw.as_u64().and_then(|index| usize::try_from(index).ok()).ok_or(Error::Schema(message))
}

fn port_terminals(case: &Value) -> Vec<Value>
{
    rows(&case["projection"]["ports"]).iter().enumerate().map(|(index,port)| {
        json!({"id":port["id"],"number":index+1,"positive_geometry_id":port["positive_geometry_id"],
            "reference_geometry_id":port["reference_geometry_id"]})
    }).collect()
}

/// @brief 봉인한 네이티브 속성과 해당 속성을 만든 원래 객체의 UUID를 맞춘다.
fn objects<'a>(document: &'a Value, case: &Value) -> Result<Vec<Object<'a>>>
{
    let names = labels(rows(&document["geometry"]))?;
    let keys = port_terminals(case);
    let terminals: BTreeSet<_> = keys.iter().flat_map(|row| [&row["positive_geometry_id"],&row["reference_geometry_id"]])
        .filter_map(Value::as_str).collect();
    let mut by_material = BTreeMap::<&str,Vec<Value>>::new();
    let mut by_layer = BTreeMap::<&str,Vec<Value>>::new();
    let mut edits = Vec::new();
    let mut feeds = Vec::new();
    let properties = rows(&case["native"]["properties"]);
    let mappings = rows(&case["projection"]["property_sources"]);
    if properties.len() != mappings.len()
    {
        return Err(Error::Integrity("네이티브 해석 속성과 봉인 원본의 개수가 다릅니다."));
    }
    for (position,(used,source)) in properties.iter().zip(mappings).enumerate()
    {
        if source["property_index"] != position
        {
            return Err(Error::Integrity("봉인 원본과 실제 속성의 순서가 다릅니다."));
        }
        let evidence = json!({"property_index":source["property_index"],"property":used,"source":source});
        let layer = source["layer_id"].as_str().ok_or(Error::Integrity("해석 속성의 봉인 적층 ID가 없습니다."))?;
        by_layer.entry(layer).or_default().push(evidence.clone());
        if let Some(material) = source["material_id"].as_str().or(source["conducting_sheet"]["material_id"].as_str())
        {
            by_material.entry(material).or_default().push(evidence.clone());
        }
        if let Some(id) = source["geometry_id"].as_str()
        {
            let original = owned(document,"geometry",id)?;
            let (kind,target) = if terminals.contains(id) {("terminal",&mut feeds)} else {("geometry",&mut edits)};
            target.push(Object::new(kind,original,evidence,&names)?);
        }
    }
    let mut result = Vec::new();
    for (id,uses) in by_material
    {
        result.push(Object::new("material",owned(document,"materials",id)?,json!({"id":id,"native_properties":uses}),&names)?);
    }
    let ports = rows(&case["native"]["ports"]);
    if ports.len() != keys.len() || ports.is_empty()
    {
        return Err(Error::Integrity("네이티브 포트와 봉인 단자 목록이 다릅니다."));
    }
    for (terminal,used) in keys.iter().zip(ports)
    {
        let id = terminal["id"].as_str().ok_or(Error::Integrity("봉인한 포트 ID가 없습니다."))?;
        if used["id"] != id
        {
            return Err(Error::Integrity("네이티브 포트 순서와 봉인 원본이 다릅니다."));
        }
        result.push(Object::new("port",owned(document,"ports",id)?,extend(used.clone(),terminal.clone()),&names)?);
    }
    result.extend(feeds);
    result.extend(edits);
    for original in rows(&document["stackup"])
    {
        let id = original["id"].as_str().unwrap_or_default();
        if let Some(uses) = by_layer.remove(id)
        {
            result.push(Object::new("layer",original,json!({"id":id,"native_properties":uses}),&names)?);
        }
    }
    if !by_layer.is_empty()
    {
        return Err(Error::Integrity("실제 적층의 봉인 원본 ID를 찾지 못했습니다."));
    }
    Ok(result)
}

fn owned<'a>(document: &'a Value, collection: &str, id: &str) -> Result<&'a Value>
{
    rows(&document[collection]).iter().find(|row| row["id"] == id)
        .ok_or(Error::Integrity("계산에 사용한 ID와 일치하는 봉인 원본이 없습니다."))
}
