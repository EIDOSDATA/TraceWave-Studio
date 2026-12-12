//! @brief KiCad와 CAM 재검수에서 원래 작업의 파일 참조를 봉인한 매니페스트와 대조한다.

use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 원래 발행 세트의 역할과 파일 식별자를 등록 순서에 의존하지 않고 확인한다.
/// @param folder 현재 프로젝트에 속한 실행 폴더의 상대 경로.
/// @param run 원래 작업에 등록된 실행 식별자.
/// @param producer 선택한 KiCad 또는 CAM 발행기 식별자.
pub(super) fn check(result: &Value, manifest: &Value, folder: &str, run: Uuid, producer: &str) -> Result<()>
{
    let snapshot = &manifest["source_snapshot"];
    if manifest["run_id"] != json!(run) || manifest["status"] != "generated_unverified"
        || result["snapshot"] != *snapshot || result["profile"] != manifest["profile"]
        || result["format"] != manifest["format"] || result["status"] != manifest["status"]
        || result["manufacturing_verified"] != false || result["physics_verified"] != false
        || result["kernel_independent"] != false
    {
        return Err(Error::Integrity("PCB 출력의 원래 작업, 형식 또는 검증 상태가 다릅니다."));
    }
    let files = manifest["files"].as_array().filter(|files| !files.is_empty())
        .ok_or(Error::Integrity("PCB 매니페스트의 파일 목록이 없습니다."))?;
    let artifacts = result["artifacts"].as_array().filter(|items| items.len() == files.len() + 1)
        .ok_or(Error::Integrity("PCB 등록 파일 수가 매니페스트와 다릅니다."))?;
    let mut pending = BTreeMap::new();
    for item in artifacts
    {
        let uri = item["uri"].as_str().ok_or(Error::Integrity("PCB 등록 파일의 위치가 없습니다."))?;
        if pending.insert(uri, item).is_some()
        {
            return Err(Error::Integrity("PCB 출력에 같은 위치의 등록 파일이 둘 이상 있습니다."));
        }
    }
    let mut take = |name: &str|
    {
        let path = format!("{folder}/{name}");
        let item = pending.remove(path.as_str()).ok_or(Error::Integrity("PCB 등록 파일의 위치가 매니페스트와 다릅니다."))?;
        if item["artifact_id"] != json!(Uuid::new_v5(&run, name.as_bytes()))
            || item["run_id"] != manifest["run_id"] || item["snapshot_id"] != snapshot["snapshot_id"]
            || item["producer"] != producer || item["profile_id"] != manifest["profile"]
            || item["status"] != manifest["status"]
        {
            return Err(Error::Integrity("PCB 파일의 식별자, 원래 실행 또는 발행 정보가 다릅니다."));
        }
        Ok(item)
    };
    let index = take("manifest.json")?;
    if index["role"] != "manifest" || index["media_type"] != "application/json"
    {
        return Err(Error::Integrity("PCB 매니페스트의 등록 역할이나 파일 형식이 다릅니다."));
    }
    for file in files
    {
        let name = file["path"].as_str().filter(|name| !name.is_empty() && !name.contains(['/', '\\']))
            .ok_or(Error::Integrity("PCB 매니페스트에 원래 파일 이름이 없습니다."))?;
        let item = take(name)?;
        for field in ["role", "media_type", "bytes", "sha256"]
        {
            if file[field].is_null() || item[field] != file[field]
            {
                return Err(Error::Integrity("PCB 등록 파일의 역할, 형식, 크기 또는 해시가 매니페스트와 다릅니다."));
            }
        }
    }
    Ok(())
}
