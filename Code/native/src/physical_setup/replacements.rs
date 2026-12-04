//! @brief 외부 조립의 교체 말단, 공여 STEP 식별자와 면 번호 대응 계약이다.

use super::{identity, placement::path};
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
