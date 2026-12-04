//! @brief 외부 조립의 교체 말단, 공여 STEP 식별자와 면 번호 대응 계약이다.

use super::{identity, placement::{is_leaf, parse_path, path}};
use crate::{Error, Result};
use crate::archive::valid_digest;
use crate::cadrun::saved_step_bytes;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// @brief 현재 저장 개정에서 각 교체 원본의 실제 바이트와 해시를 묶는다.
pub(crate) fn required_sources(parts: &[Value], part: &Value) -> Result<Vec<Value>>
{
    let replacements = part["instance_replacements"].as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Resource("STEP 말단 교체는 원본당 최대 16개입니다."))?;
    let mut prior = None;
    let mut needed = BTreeMap::new();
    for row in replacements
    {
        let fields = row.as_object().filter(|row| row.len() == 4
            && ["path", "source_part_id", "source_sha256", "faces"].iter().all(|key| row.contains_key(*key)))
            .ok_or(Error::Schema("STEP 교체의 경로, 원본 ID, 해시 및 면 대응이 필요합니다."))?;
        let current = path(&fields["path"])?;
        if prior.as_ref().is_some_and(|prior| prior >= &current)
        {
            return Err(Error::Conflict("STEP 말단 교체 경로는 중복 없이 번호 순서여야 합니다."));
        }
        prior = Some(current);
        check_faces(&fields["faces"])?;
        let id = identity(&fields["source_part_id"])?;
        let digest = fields["source_sha256"].as_str().filter(|value| valid_digest(value))
            .ok_or(Error::Integrity("STEP 교체 원본의 SHA-256이 필요합니다."))?;
        let donor = parts.iter().find(|candidate| candidate["id"] == json!(id) && candidate["id"] != part["id"]
            && candidate["kind"] == "step" && candidate["step"]["sha256"] == digest)
            .ok_or(Error::Conflict("지정한 STEP 교체 원본의 현재 해시 또는 ID가 다릅니다."))?;
        if let std::collections::btree_map::Entry::Vacant(entry) = needed.entry(id)
        {
            entry.insert(json!({"id":id,"source_step":{"sha256":digest,"bytes":saved_step_bytes(&donor["step"])?.len()}}));
        }
    }
    Ok(needed.into_values().collect())
}

fn check_faces(faces: &Value) -> Result<()>
{
    let faces = faces.as_array().filter(|rows| rows.len() <= 256)
        .ok_or(Error::Schema("교체 STEP의 원본 면과 새 면 대응은 최대 256개입니다."))?;
    let mut old = BTreeSet::new();
    for pair in faces
    {
        let indices = pair.as_array().filter(|pair| pair.len() == 2
            && pair.iter().all(|value| value.as_u64().is_some_and(|index| (1..=256).contains(&index))))
            .ok_or(Error::Schema("원본 면과 새 면의 번호가 1~256 범위여야 합니다."))?;
        if !old.insert(indices[0].as_u64().expect("검사한 원본 면 번호가 필요합니다."))
        {
            return Err(Error::Schema("동일한 원본 면에는 새 면 하나만 대응합니다."));
        }
    }
    Ok(())
}

/// @brief 편집 문자열의 원본 STEP ID를 현재 해시에 연결하고 면 번호 쌍을 읽는다.
pub(super) fn parse_replacements(text: &str, setup: &Value) -> Result<Value>
{
    let parts = super::rows(setup, "parts")?;
    let mut parsed = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty())
    {
        if parsed.len() >= 16
        {
            return Err(Error::Resource("STEP 말단 교체는 원본당 최대 16개입니다."));
        }
        let columns = line.split_whitespace().collect::<Vec<_>>();
        let source_id = columns.get(1).ok_or(Error::Schema("말단 경로와 저장한 교체 원본 ID를 지정하십시오."))?;
        let donor = parts.iter().find(|part| part["id"] == *source_id && part["kind"] == "step")
            .ok_or(Error::Schema("저장한 STEP 교체 원본을 선택하십시오."))?;
        let location = parse_path(columns[0])?;
        let faces = columns[2..].iter().map(|pair| {
            let (old, new) = pair.split_once('=').ok_or(Error::Schema("STEP 면 대응에는 원본면=새면 형식이 필요합니다."))?;
            let number = |text: &str| {
                if !(1..=3).contains(&text.len()) || !text.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return Err(Error::Schema("STEP 원본과 교체 면 번호는 숫자여야 합니다."));
                }
                text.parse::<u16>().map_err(|_| Error::Schema("STEP의 면 번호를 읽을 수 없습니다."))
            };
            Ok([number(old)?, number(new)?])
        }).collect::<Result<Vec<_>>>()?;
        let row = json!({"path":location,"source_part_id":source_id,"source_sha256":donor["step"]["sha256"],"faces":faces});
        check_faces(&row["faces"])?;
        if parsed.insert(location, row).is_some()
        {
            return Err(Error::Conflict("같은 STEP 말단에 교체 원본을 두 번 지정했습니다."));
        }
    }
    if parsed.is_empty()
    {
        return Ok(Value::Null);
    }
    Ok(json!(parsed.into_values().collect::<Vec<_>>()))
}

/// @brief 검토한 원본의 면 종류를 실제 말단 경로와 B-rep 면 번호로 조회한다.
pub(super) fn face_kind<'a>(inspection: &'a Value, path: &Value, index: &Value) -> Option<&'a str>
{
    let leaf = inspection["mate_faces"].as_array()?.iter().find(|leaf| leaf["path"] == *path)?;
    leaf["faces"].as_array()?.iter().find(|face| face["index"] == *index)?["kind"].as_str()
}

/// @brief 지정한 원본 말단과 교체 단일 고체의 평면·원통축 대응을 실제 검토 결과로 확인한다.
pub(super) fn check_inspections(setup: &Value, part: &Value, original: &Value, mut inspect: impl FnMut(&Value) -> Result<Value>)
    -> Result<()>
{
    let parts = super::rows(setup, "parts")?;
    required_sources(parts, part)?;
    let nodes = original["assembly_instances"].as_array().ok_or(Error::Integrity("원본 STEP의 조립 미리보기가 필요합니다."))?;
    let mut donors = BTreeMap::new();
    for row in part["instance_replacements"].as_array().into_iter().flatten()
    {
        if !is_leaf(nodes, &row["path"])
        {
            return Err(Error::Schema("교체할 말단 경로가 원본 조립에 없습니다."));
        }
        let digest = row["source_sha256"].as_str().expect("검사한 교체 원본의 해시가 필요합니다.");
        if let std::collections::btree_map::Entry::Vacant(entry) = donors.entry(digest)
        {
            let selected = parts.iter().find(|donor| donor["id"] == row["source_part_id"])
                .ok_or(Error::Conflict("교체 STEP 원본이 현재 개정에 없습니다."))?;
            let inspected = inspect(&selected["step"])?;
            if inspected["shape"] != "single_solid"
            {
                return Err(Error::Schema("교체 원본에는 닫힌 STEP 단일 고체를 선택하십시오."));
            }
            entry.insert(inspected);
        }
        for pair in row["faces"].as_array().into_iter().flatten()
        {
            let before = face_kind(original, &row["path"], &pair[0]);
            let after = face_kind(&donors[digest], &json!([1]), &pair[1]);
            if before.is_none() || before != after
            {
                return Err(Error::Schema("원본 면과 교체 면에서 같은 종류의 평면 또는 원통축을 지정하십시오."));
            }
        }
    }
    Ok(())
}
