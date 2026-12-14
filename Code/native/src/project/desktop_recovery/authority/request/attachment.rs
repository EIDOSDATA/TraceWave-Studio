//! @brief 측정 첨부의 최초 등록 응답과 프로젝트 안에 보존된 원문을 읽기 전용으로 대조한다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json};
use crate::canonical::sha256;
use crate::project::{MEASUREMENT_PROFILE, read_limited};
use crate::project::measurement_attachment::{
    MAX_MEASUREMENT_ATTACHMENT_BYTES, attachment_digest, attachment_id, validate_attachment_input,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{fs, io};

mod restored;

#[cfg(test)]
mod tests;

/// @brief 설명이나 응답 중 한쪽만 남은 경우에도 미접수로 처리하지 않고 무결성을 확인한다.
pub(super) fn registered(state: &State, id: Uuid) -> bool
{
    let identity = json!(id);
    state.measurement_attachments.contains_key(&id) || state.measurement_receipts.values().any(|entry|
    {
        entry.response["attachment_id"] == identity || entry.response["id"] == identity
    })
}

/// @brief 응답의 첨부 식별자와 등록 식별자가 같은 정규 UUID인지 확인한다.
pub(super) fn receipt_id(response: &Value) -> Result<Uuid>
{
    let id = response["attachment_id"].as_str().and_then(|text| Uuid::parse_str(text).ok())
        .ok_or(Error::Integrity("측정 첨부 영수증에 첨부 ID가 없습니다."))?;
    if response["id"] != json!(id) || response["attachment_id"] != response["id"]
    {
        return Err(Error::Integrity("측정 첨부 영수증의 두 등록 ID가 다릅니다."));
    }
    Ok(id)
}

/// @brief 각 보존 폴더와 파일이 원래 위치에 있는 일반 항목인지 확인하고 링크를 따라가지 않는다.
fn check_member(path: &Path, directory: bool) -> Result<()>
{
    let kind = fs::symlink_metadata(path)?.file_type();
    if (directory && !kind.is_dir()) || (!directory && !kind.is_file()) || path.canonicalize()? != path
    {
        return Err(Error::Integrity("측정 첨부의 보존 폴더 또는 원문 파일이 원래 위치와 다릅니다."));
    }
    Ok(())
}

/// @brief 복원한 프로젝트는 보존 색인의 원래 경로를 사용하고 일반 프로젝트는 현재 사본 이름을 사용한다.
fn project_path(root: &Path) -> Result<String>
{
    let archive = root.join("archive");
    match check_member(&archive, true).and_then(|_| check_member(&archive.join("restore-index.json"), false))
    {
        Ok(()) =>
        {
            return crate::archive::archive_origin(root)?.0
                .ok_or(Error::Integrity("측정 첨부의 프로젝트 복원 색인이 사라졌습니다."));
        }
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let name = root.file_name().and_then(|part| part.to_str())
        .ok_or(Error::Integrity("측정 첨부의 프로젝트 폴더 이름을 확인할 수 없습니다."))?;
    Ok(format!("projects/{name}"))
}

/// @brief 응답에 들어 있는 경로를 열지 않고 소유 프로젝트와 등록 ID로 고정 경로를 다시 만든다.
fn source(root: &Path, folder: &str, name: &str, artifact: &Value, limit: u64) -> Result<Vec<u8>>
{
    let uri = format!("{folder}/{name}");
    crate::archive::validate_path(&uri)?;
    let length = artifact["bytes"].as_u64().filter(|bytes| (1..=limit).contains(bytes))
        .ok_or(Error::Integrity("측정 첨부에 등록된 원문 길이가 허용 범위를 벗어났습니다."))?;
    if artifact["uri"] != uri || !artifact["sha256"].as_str().is_some_and(crate::archive::valid_digest)
        || artifact.as_object().is_none_or(|fields| fields.len() != 3)
    {
        return Err(Error::Integrity("측정 첨부의 보존 위치 또는 원문 해시가 올바르지 않습니다."));
    }
    let mut file = root.to_path_buf();
    for part in folder.split('/')
    {
        file.push(part);
        check_member(&file, true)?;
    }
    file.push(name);
    check_member(&file, false)?;
    let raw = read_limited(&file, length).map_err(|error| match error
    {
        Error::Resource(_) => Error::Integrity("측정 첨부 원문이 등록한 길이를 넘었습니다."),
        error => error,
    })?;
    if raw.len() as u64 != length || artifact["sha256"] != sha256(&raw)
    {
        return Err(Error::Integrity("측정 첨부의 원문 길이 또는 해시가 등록 내용과 다릅니다."));
    }
    Ok(raw)
}

/// @brief 같은 첨부의 각 등록 키가 다른 접수에도 쓰였는지 검사한다. 원래 키나 원문은 반환하지 않는다.
fn receipt_count(state: &State, id: Uuid, response: &Value, digest: &str) -> Result<usize>
{
    let mut count = 0;
    let identity = json!(id);
    for (key, entry) in &state.measurement_receipts
    {
        if entry.response["attachment_id"] != identity && entry.response["id"] != identity
        {
            continue;
        }
        if state.receipts.contains_key(key) || state.jobs.contains_key(key) || state.cancellations.contains_key(key)
            || state.archive_receipts.contains_key(key) || state.selection_receipts.contains_key(key)
            || state.study_receipts.contains_key(key) || state.rf_validation_receipts.contains_key(key)
            || state.pcb_import_receipts.contains_key(key)
        {
            return Err(Error::Integrity("측정 첨부와 다른 접수가 같은 요청 키를 사용했습니다."));
        }
        if entry.response != *response || entry.digest != digest
        {
            return Err(Error::Integrity("측정 첨부의 등록 응답 또는 원래 요청 해시가 보존 원문과 다릅니다."));
        }
        count += 1;
    }
    if count == 0
    {
        return Err(Error::Integrity("측정 첨부의 등록 영수증을 찾을 수 없습니다."));
    }
    Ok(count)
}

/// @brief 첨부 등록은 설계 개정을 만들지 않으므로 측정 자료 적용이나 실측 판정으로 표시하지 않는다.
pub(super) fn report(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid) -> Result<Value>
{
    let root = path.canonicalize()?;
    let owner = project_path(&root)?;
    let restored;
    let descriptor = match state.measurement_attachments.get(&id)
    {
        Some(descriptor) => descriptor,
        None =>
        {
            restored = restored::descriptor(&root, &owner, header, state, id)?;
            &restored
        }
    };
    validate_attachment_input(descriptor).map_err(|_| Error::Integrity("측정 첨부의 이름·역할·형식을 확인할 수 없습니다."))?;
    let artifact = &descriptor["artifact"];
    let checksum = artifact["sha256"].as_str().ok_or(Error::Integrity("측정 첨부의 원문 해시가 없습니다."))?;
    if descriptor.as_object().is_none_or(|fields| fields.len() != 5) || descriptor["id"] != json!(id)
        || attachment_id(header.project_id, descriptor, checksum)? != id
    {
        return Err(Error::Integrity("측정 첨부의 등록 ID가 소유 프로젝트 또는 설명과 다릅니다."));
    }
    let folder = format!("{owner}/measurement-attachments/{id}");
    let raw = source(&root, &folder, "source.bin", artifact, MAX_MEASUREMENT_ATTACHMENT_BYTES as u64).map_err(|error| match error
    {
        Error::Io(error) if error.kind() == io::ErrorKind::NotFound => Error::MissingArtifact("보존한 측정 첨부 원문이 없습니다."),
        error => error,
    })?;
    let digest = attachment_digest(&json!({
        "name":descriptor["name"], "role":descriptor["role"], "media_type":descriptor["media_type"],
        "content_base64":STANDARD.encode(&raw), "sha256":checksum,
    }))?;
    let mut response = descriptor.clone();
    response["project_id"] = json!(header.project_id);
    response["attachment_id"] = json!(id);
    let count = receipt_count(state, id, &response, &digest)?;
    Ok(json!({
        "kind":"attachment", "profile":MEASUREMENT_PROFILE, "id":id, "input":null, "name":descriptor["name"],
        "role":descriptor["role"], "media_type":descriptor["media_type"], "bytes":raw.len(),
        "sha256":checksum, "receipts":count,
    }))
}
