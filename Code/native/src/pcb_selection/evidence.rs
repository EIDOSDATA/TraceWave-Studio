//! @brief 후보가 참조하는 과거 선택 원문과 공유 출처를 보존한다.

use super::{Error, POOL, PROFILE, Result, Value, canonical_bytes, json, list, selection, sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn retain(document: &Value, candidate: &Value, mut current: Value) -> Result<(Value, Vec<Value>)>
{
    let mut missing = BTreeSet::new();
    collect_references(candidate, &mut missing);
    remove_present(&mut missing, list(&current["evidence"])?);
    let mut retained = Vec::new();
    if let Some(previous) = selection(document)?
    {
        let mut expanded = expand(previous)?;
        let history = expanded.as_object_mut().and_then(|fields| fields.remove("history"));
        let history = history.as_ref().map_or(Ok(&[][..]), list)?;
        if history.len() > 32
        {
            return Err(Error::Resource("PCB 선택 이력은 최대 32개입니다."));
        }
        for record in std::iter::once(&expanded).chain(history)
        {
            let evidence = list(&record["evidence"])?;
            let before = missing.len();
            remove_present(&mut missing, evidence);
            if missing.len() != before
            {
                for entry in evidence
                {
                    verify_entry(entry)?;
                }
                retained.push(record.clone());
            }
        }
    }
    if !missing.is_empty()
    {
        return Err(Error::Schema("후보가 참조하는 이전 PCB 출처 사본이 없습니다."));
    }
    if retained.len() > 32
    {
        return Err(Error::Resource("PCB 선택 이력은 최대 32개입니다."));
    }
    let summary = retained.iter().map(|record| {
        Ok(json!({"selection_id":record["id"],"catalog":record["catalog"],
            "evidence_ids":list(&record["evidence"])?.iter().map(|entry| &entry["id"]).collect::<Vec<_>>()}))
    }).collect::<Result<Vec<_>>>()?;
    if !retained.is_empty()
    {
        current["history"] = json!(retained);
    }
    Ok((pool(current)?,summary))
}

fn collect_references<'a>(value: &'a Value, references: &mut BTreeSet<&'a str>)
{
    match value
    {
        Value::Object(object) =>
        {
            if let Some(refs) = object.get("source_refs").and_then(Value::as_array)
            {
                references.extend(refs.iter().filter_map(Value::as_str).filter(|reference| reference.starts_with("evidence:")));
            }
            for value in object.values()
            {
                collect_references(value, references);
            }
        }
        Value::Array(values) =>
        {
            for value in values
            {
                collect_references(value, references);
            }
        }
        _ => (),
    }
}

fn remove_present(missing: &mut BTreeSet<&str>, evidence: &[Value])
{
    for entry in evidence
    {
        if let Some(id) = entry["id"].as_str()
        {
            missing.remove(id);
        }
    }
}

fn verify_entry(entry: &Value) -> Result<()>
{
    let raw = entry["raw_json"].as_str().ok_or(Error::Integrity("보존한 PCB 출처에 원문이 없습니다."))?;
    let digest = sha256(raw.as_bytes());
    if entry["snapshot_sha256"] != digest || (entry["scope"] == "complete" && entry["original_sha256"] != digest)
    {
        return Err(Error::Integrity("보존한 PCB 출처의 원문 해시가 다릅니다."));
    }
    Ok(())
}

fn expand(selection: &Value) -> Result<Value>
{
    let mut expanded = selection.clone();
    if selection["schema"] != POOL
    {
        return Ok(expanded);
    }
    let entries = list(&selection["evidence_pool"])?;
    check_pool(entries)?;
    let mut by_id = BTreeMap::new();
    for entry in entries
    {
        let id = entry["id"].as_str().ok_or(Error::Integrity("공유 출처에 안정 ID가 필요합니다."))?;
        if by_id.insert(id, entry).is_some()
        {
            return Err(Error::Integrity("공유 출처의 ID가 중복됩니다."));
        }
    }
    expanded.as_object_mut().expect("PCB 채택 객체를 검사했습니다.").remove("evidence_pool");
    let mut used = BTreeSet::new();
    expand_record(&mut expanded, &by_id, &mut used)?;
    if let Some(history) = expanded.get_mut("history")
    {
        let history = history.as_array_mut().filter(|history| history.len() <= 32)
            .ok_or(Error::Resource("PCB 선택 이력은 최대 32개입니다."))?;
        for record in history
        {
            if record["schema"] != PROFILE
            {
                return Err(Error::Version("PCB 선택 이력의 버전이 다릅니다."));
            }
            expand_record(record, &by_id, &mut used)?;
        }
    }
    if used.len() != by_id.len()
    {
        return Err(Error::Integrity("참조되지 않은 PCB 공유 출처가 있습니다."));
    }
    Ok(expanded)
}

fn expand_record<'a>(record: &mut Value, entries: &BTreeMap<&'a str, &'a Value>, used: &mut BTreeSet<&'a str>) -> Result<()>
{
    let mut resolved = Vec::new();
    let mut unique = BTreeSet::new();
    for reference in list(&record["evidence"])?
    {
        let reference = reference.as_str().ok_or(Error::Integrity("공유 근거 참조에 안정 ID가 필요합니다."))?;
        let (&id, &entry) = entries.get_key_value(reference).ok_or(Error::Integrity("PCB 공유 원문에서 참조한 ID를 찾을 수 없습니다."))?;
        if !unique.insert(id)
        {
            return Err(Error::Integrity("같은 선택 안의 공유 근거가 중복됩니다."));
        }
        used.insert(id);
        resolved.push(entry);
    }
    record["schema"] = json!(PROFILE);
    record["evidence"] = json!(resolved);
    Ok(())
}

fn pool(expanded: Value) -> Result<Value>
{
    let length = canonical_bytes(&expanded)?.len();
    if length <= 32 * 1024
    {
        return Ok(expanded);
    }
    let mut pooled = expanded.clone();
    let mut evidence: Vec<Value> = Vec::new();
    pool_record(&mut pooled, &mut evidence)?;
    if let Some(history) = pooled.get_mut("history").and_then(Value::as_array_mut)
    {
        for record in history
        {
            pool_record(record, &mut evidence)?;
        }
    }
    pooled["schema"] = json!(POOL);
    pooled["evidence_pool"] = json!(&evidence);
    if canonical_bytes(&pooled)?.len() < length
    {
        check_pool(&evidence)?;
        return Ok(pooled);
    }
    Ok(expanded)
}

fn pool_record(record: &mut Value, evidence: &mut Vec<Value>) -> Result<()>
{
    let mut ids = Vec::new();
    for entry in list(&record["evidence"])?
    {
        let id = entry["id"].as_str().ok_or(Error::Integrity("공유 출처에 안정 ID가 필요합니다."))?;
        if let Some(shared) = evidence.iter().find(|previous| previous["id"] == id)
        {
            if shared != entry
            {
                return Err(Error::Integrity("같은 PCB 출처 ID의 원문이 다릅니다."));
            }
        }
        else
        {
            evidence.push(entry.clone());
        }
        ids.push(id);
    }
    record["evidence"] = json!(ids);
    Ok(())
}

fn check_pool(entries: &[Value]) -> Result<()>
{
    if entries.len() > 256 || canonical_bytes(&json!(entries))?.len() > 128 * 1024
    {
        return Err(Error::Resource("PCB 공유 출처의 128 KiB 상한을 초과했습니다."));
    }
    Ok(())
}
