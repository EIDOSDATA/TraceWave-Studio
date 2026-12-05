//! @brief 봉인된 계산 객체의 수량 근거, 채택 원문과 제조 형상 계보를 읽는다.

use super::solver_conditions::rows;
use crate::{Error, Result, canonical::catalog_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct Parameter<'a>
{
    original: &'a Value,
    fields: Vec<String>,
}

pub(super) struct Sources<'a>
{
    document: &'a Value,
    locations: Vec<(&'a str,Vec<String>)>,
    parameters: BTreeMap<&'a str,Parameter<'a>>,
    evidence: BTreeMap<&'a str,&'a Value>,
    citations: BTreeMap<&'a str,Vec<Value>>,
}

impl<'a> Sources<'a>
{
    /// @brief 계산 당시 선택한 원문과 현재 선택 객체의 명시 출처를 같은 순서로 정리한다.
    pub(super) fn read(document: &'a Value, original: &'a Value, kind: &str) -> Result<Self>
    {
        let mut result = Self {document,locations:Vec::new(),parameters:BTreeMap::new(),evidence:BTreeMap::new(),
            citations:BTreeMap::new()};
        result.walk(original,"")?;
        result.catalog(original,kind)?;
        Ok(result)
    }

    fn locate(&mut self, reference: &'a str, field: String)
    {
        if let Some((_,paths)) = self.locations.iter_mut().find(|(stored,_)| *stored == reference)
        {
            if !paths.contains(&field)
            {
                paths.push(field);
            }
        }
        else
        {
            self.locations.push((reference,vec![field]));
        }
    }

    fn walk(&mut self, value: &'a Value, field: &str) -> Result<()>
    {
        if let Some(array) = value.as_array()
        {
            for (index,child) in array.iter().enumerate()
            {
                self.walk(child,&format!("{field}[{index}]"))?;
            }
        }
        if let Some(object) = value.as_object()
        {
            if let Some(id) = value["parameter_id"].as_str()
            {
                return self.parameter(id,field);
            }
            for reference in rows(&value["source_refs"]).iter().filter_map(Value::as_str)
            {
                self.locate(reference,field_path(field,"source_refs"));
            }
            if let Some(reference) = value["source_ref"].as_str()
            {
                self.locate(reference,field_path(field,"source_ref"));
            }
            for (key,child) in object.iter().filter(|(key,_)| !matches!(key.as_str(),"source_refs" | "source_ref"))
            {
                self.walk(child,&field_path(field,key))?;
            }
        }
        Ok(())
    }

    fn parameter(&mut self, identity: &'a str, field: &str) -> Result<()>
    {
        let mut pending = vec![(identity,field.to_owned())];
        while let Some((key,path)) = pending.pop()
        {
            if let Some(found) = self.parameters.get_mut(key)
            {
                if !found.fields.contains(&path)
                {
                    found.fields.push(path);
                }
                continue;
            }
            let original = self.document["parameters"].get(key)
                .ok_or(Error::Integrity("봉인한 계산 원본이 없는 매개변수를 참조합니다."))?;
            self.parameters.insert(key,Parameter {original,fields:vec![path]});
            let location = format!("parameters.{key}");
            self.walk(&original["quantity"],&format!("{location}.quantity"))?;
            pending.extend(original["expression"]["bindings"].as_object().into_iter().flat_map(|bindings| bindings.iter().rev())
                .filter_map(|(key,value)| Some((value.as_str()?,format!("{location}.expression.bindings.{key}")))));
        }
        Ok(())
    }

    fn catalog(&mut self, original: &'a Value, kind: &str) -> Result<()>
    {
        let Some(selection) = self.document["extensions"].get("rfad.pcb-selection") else
        {
            return Ok(());
        };
        let collection = match kind
        {
            "material" => "materials",
            "port" => "ports",
            "layer" => "stackup",
            _ => "geometry",
        };
        let records = std::iter::once(selection).chain(rows(&selection["history"]));
        let entries: Vec<_> = if selection["schema"] == "rfad.pcb-selection/0.2"
        {
            rows(&selection["evidence_pool"]).iter().collect()
        }
        else
        {
            records.clone().flat_map(|record| rows(&record["evidence"])).collect()
        };
        for row in entries
        {
            if let Some(reference) = row["id"].as_str()
            {
                self.evidence.insert(reference,row);
            }
        }
        let mut ordered = Vec::new();
        for record in records
        {
            for decision in rows(&record["decisions"])
            {
                let target = &decision["target"];
                if target["collection"] != collection || target["id"] != original["id"]
                {
                    continue;
                }
                let Some((reference,field)) = decision["evidence_id"].as_str().zip(target["field"].as_str()) else
                {
                    continue;
                };
                let selected = field.split('.').try_fold(original, |value,key| value.get(key));
                let Some(selected) = selected.filter(|value| !value.is_null()) else
                {
                    continue;
                };
                if let Some(encoded) = decision["value_json"].as_str()
                    && catalog_bytes(selected)? == encoded.as_bytes()
                {
                    if !ordered.contains(&reference)
                    {
                        ordered.push(reference);
                    }
                    self.citations.entry(reference).or_default().push(json!({"field":field,"basis":decision["basis"],
                        "pointer":decision["source_pointer"],"reason":decision["reason"],"catalog":record["catalog"]}));
                }
            }
        }
        for reference in ordered
        {
            let paths: Vec<_> = self.citations[reference].iter().filter_map(|row| row["field"].as_str().map(str::to_owned)).collect();
            for path in paths
            {
                self.locate(reference,path);
            }
        }
        Ok(())
    }

    pub(super) fn list(&self) -> Vec<Value>
    {
        self.locations.iter().map(|(reference,fields)| json!({"reference":reference,"fields":fields})).collect()
    }

    pub(super) fn parameters(&self) -> Value
    {
        let fields: BTreeMap<_,_> = self.parameters.iter().map(|(id,entry)| {
            (*id,json!({"fields":entry.fields,"original":entry.original}))
        }).collect();
        json!(fields)
    }

    pub(super) fn item(&self, index: usize) -> Result<Value>
    {
        let (reference,fields) = self.locations.get(index)
            .ok_or(Error::Schema("선택 입력에 기록된 출처 번호가 아닙니다."))?;
        Ok(json!({"reference":reference,"fields":fields,"record":self.evidence.get(reference),
            "citations":self.citations.get(reference).map(Vec::as_slice).unwrap_or_default()}))
    }
}

fn field_path(parent: &str, child: &str) -> String
{
    if parent.is_empty() { child.to_owned() } else { format!("{parent}.{child}") }
}

pub(super) fn changed_fields(original: &Value, current: &Value) -> Vec<String>
{
    let keys: BTreeSet<_> = [original,current].into_iter().flat_map(|row| row.as_object().into_iter().flat_map(|row| row.keys())).collect();
    keys.into_iter().filter(|key| original.get(*key) != current.get(*key)).cloned().collect()
}

/// @brief 봉인 원본이 가리키는 제조 출처와 현재 도체의 바뀐 필드를 표시한다.
pub(super) fn lineage(document: &Value, current: &Value, original: &Value) -> Result<Value>
{
    let identity = &original["id"];
    let imports: Vec<_> = rows(&document["pcb"]["imports"]).iter().filter_map(|row| {
        let bindings: Vec<_> = rows(&row["bindings"]).iter().filter(|binding| binding["collection"] == "geometry" && &binding["id"] == identity)
            .map(|binding| &binding["source_object_id"]).collect();
        (!bindings.is_empty()).then(|| json!({"id":row["id"],"format":row["format"],"format_version":row["format_version"],
            "source_objects":bindings,"source_files":row["source_files"],"report":row["report"]}))
    }).collect();
    let edits: Vec<_> = rows(&document["extensions"]["rfad.precision-origin"]["records"]).iter()
        .filter(|row| rows(&row["before"]).iter().chain(rows(&row["after"])).any(|shape| &shape["id"] == identity))
        .map(|row| json!({"id":row["id"],"operation":row["operation"],"base_revision":row["base_revision"],"record_hash":row["record_hash"]}))
        .collect();
    let recent = rows(&current["geometry"]).iter().find(|row| &row["id"] == identity);
    let fields = recent.map_or_else(Vec::new, |row| changed_fields(original,row));
    let state = if recent.is_none() {"removed"} else if fields.is_empty() {"same"} else {"edited"};
    Ok(json!({"original_sha256":canonical_hash(original)?,"imports":imports,"precision_edits":edits,
        "current_revision_id":current["revision_id"],"current_state":state,"changed_fields":fields}))
}
