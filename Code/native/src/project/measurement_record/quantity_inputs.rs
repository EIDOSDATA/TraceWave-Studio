//! @brief 현재 수량의 원래 입력을 봉인한 기록의 개정 계보에서 읽는다.

use super::{Error, MeasurementSource, Project, RECORD_LIMIT, Result, registry_entry, uuid_value, validate_wrapper};
use crate::project::measurement_context::published_entry;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

impl Project
{
    pub(super) fn measurement_quantity_inputs(&self, revision: Uuid, selected: &Value, source: &MeasurementSource) -> Result<Map<String, Value>>
    {
        let mut inputs = Map::new();
        let mut seen_fields = BTreeSet::new();
        collect(selected,&mut seen_fields,&mut inputs);
        let mut previous = selected["record"]["previous_record_id"].clone();
        if previous.is_null()
        {
            return Ok(inputs);
        }
        let document = self.measurement_revision(revision)?;
        let anchor = &selected["record"]["data_anchor"];
        let mut seen_records = BTreeSet::from([uuid_value(&selected["record"]["id"])?]);
        while !previous.is_null()
        {
            let id = uuid_value(&previous)?;
            if !seen_records.insert(id)
            {
                return Err(Error::Integrity("측정 수량의 기록 계보가 순환합니다."));
            }
            let entry = registry_entry(&document,"records",id)?
                .ok_or(Error::MissingArtifact("측정 수량의 이전 기록이 없습니다."))?;
            let stored = self.measurement_artifact_json(&entry["artifact"],RECORD_LIMIT)?;
            let record = validate_wrapper(&stored,entry)?;
            if record["data_anchor"] != *anchor
            {
                let (_,original,_) = published_entry(&self.measurement_publications()?,entry,"records")?;
                let ancestor = self.measurement_source(&record["data_anchor"],original)?;
                if ancestor.source != source.source || ancestor.pin != source.pin
                {
                    return Err(Error::Integrity("측정 수량의 이전 기록이 다른 원본에 연결됐습니다."));
                }
            }
            collect(&stored,&mut seen_fields,&mut inputs);
            previous = record["previous_record_id"].clone();
        }
        Ok(inputs)
    }
}

fn collect(stored: &Value, seen: &mut BTreeSet<String>, inputs: &mut Map<String, Value>)
{
    let changes = &stored["input"]["parameters"]["changes"];
    if let Some(values) = changes["values"].as_object()
    {
        seen.extend(values.keys().cloned());
    }
    if let Some(quantities) = changes["quantities"].as_object()
    {
        for (field, value) in quantities
        {
            if seen.insert(field.clone()) && !value.is_null()
            {
                inputs.insert(field.clone(),value.clone());
            }
        }
    }
}
