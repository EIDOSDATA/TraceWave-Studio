//! @brief 접수 순서대로 원문 조각을 확인하고 전체가 도착했을 때만 선언한 해시와 대조한다.

use super::*;
use crate::canonical::sha256;
use crate::project::read_limited;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{collections::BTreeSet, fs, io};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

/// @brief 새 전송은 현재 폴더명, 보존 묶음 복원 뒤 전송은 복원 색인의 원래 프로젝트 경로를 사용한다.
pub(super) fn prefix(root: &Path, id: Uuid) -> Result<String>
{
    let mut path = root.to_path_buf();
    for (part, directory) in [("archive", true), ("restore-index.json", false)]
    {
        path.push(part);
        let kind = match fs::symlink_metadata(&path)
        {
            Ok(metadata) => metadata.file_type(),
            Err(error) if error.kind() == io::ErrorKind::NotFound =>
            {
                let name = root.file_name().and_then(|name| name.to_str())
                    .ok_or(Error::Integrity("PCB 원문의 소유 폴더를 확인할 수 없습니다."))?;
                return Ok(format!("projects/{name}/pcb-imports/{id}"));
            }
            Err(error) => return Err(error.into()),
        };
        if (directory && !kind.is_dir()) || (!directory && !kind.is_file()) || path.canonicalize()? != path
        {
            return Err(Error::Integrity("PCB 원문 소유자의 복원 색인 위치가 올바르지 않습니다."));
        }
    }
    let owner = crate::archive::archive_origin(root)?.0.filter(|owner| owner.split('/').count() == 2)
        .ok_or(Error::Integrity("PCB 원문의 복원 경로를 확인할 수 없습니다."))?;
    Ok(format!("{owner}/pcb-imports/{id}"))
}

/// @brief 등록된 경로를 직접 열지 않고 소유 프로젝트 아래에 정해진 상대 경로만 연다.
pub(super) fn read(root: &Path, uri: &str, reference: &Value, limit: u64) -> Result<Vec<u8>>
{
    let size = reference["bytes"].as_u64().filter(|size| (1..=limit).contains(size))
        .ok_or(Error::Integrity("PCB 원문의 등록 크기가 올바르지 않습니다."))?;
    if reference["uri"] != uri || !reference["sha256"].as_str().is_some_and(crate::archive::valid_digest)
        || crate::archive::validate_path(uri).is_err()
    {
        return Err(Error::Integrity("PCB 원문의 보존 위치 또는 해시가 다릅니다."));
    }
    let bytes = read_member(root, uri, size).map_err(|error| match error
    {
        Error::Io(error) if error.kind() == io::ErrorKind::NotFound => Error::MissingArtifact("보존한 PCB 원문이 없습니다."),
        Error::Resource(_) => Error::Integrity("PCB 원문이 등록한 크기보다 큽니다."),
        error => error,
    })?;
    if bytes.len() as u64 != size || reference["sha256"] != sha256(&bytes)
    {
        return Err(Error::Integrity("PCB 원문과 등록한 길이 또는 해시가 다릅니다."));
    }
    Ok(bytes)
}

/// @brief 상위 폴더부터 실제 파일까지 링크와 다른 위치로 연결된 항목을 거절한다.
fn read_member(root: &Path, uri: &str, size: u64) -> Result<Vec<u8>>
{
    let mut path = root.to_path_buf();
    let mut parts = uri.split('/').peekable();
    while let Some(part) = parts.next()
    {
        path.push(part);
        let kind = fs::symlink_metadata(&path)?.file_type();
        if (parts.peek().is_some() && !kind.is_dir()) || (parts.peek().is_none() && !kind.is_file())
            || path.canonicalize()? != path
        {
            return Err(Error::Integrity("PCB 원문이 프로젝트의 일반 파일이 아닙니다."));
        }
    }
    read_limited(&path, size)
}

/// @brief 누락된 조각이나 다른 파일에 접수된 바이트를 이 파일의 진행량에 포함하지 않는다.
fn chunks(root: &Path, prefix: &str, id: Uuid, index: usize, file: &Value, ledger: &mut receipts::Ledger) -> Result<Vec<u8>>
{
    let mut raw = Vec::new();
    for item in file["chunks"].as_array().ok_or(Error::Integrity("PCB 원문 조각 목록이 없습니다."))?
    {
        let offset = raw.len() as u64;
        let hash = item["sha256"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Integrity("PCB 원문 조각의 해시가 올바르지 않습니다."))?;
        let uri = format!("{prefix}/chunks/{index}/{offset}-{hash}.bin");
        let remaining = file["received"].as_u64().unwrap_or_default().saturating_sub(offset);
        let part = read(root, &uri, item, remaining.min(PCB_IMPORT_CHUNK_BYTES as u64))?;
        let input = json!({"upload_id":id, "path":file["path"], "offset":offset, "content_base64":STANDARD.encode(&part)});
        raw.extend_from_slice(&part);
        let received = raw.len() as u64;
        ledger.check("chunk", &input, json!({
            "upload_id":id, "path":file["path"], "received":received, "complete":file["bytes"] == received,
        }))?;
    }
    Ok(raw)
}

/// @brief 데스크톱 직접 선택은 봉인 원문을, 공개 전송은 원문 조각과 봉인본을 각각 확인한다.
pub(super) fn verify(root: &Path, id: Uuid, upload: &Value, ledger: &mut receipts::Ledger, desktop: bool) -> Result<Vec<Value>>
{
    let limits = pcb_import_capabilities();
    let format = upload["format"].as_str().unwrap_or_default();
    let max_files = limits["max_files"].as_u64().unwrap_or_default();
    let files = upload["files"].as_array().filter(|rows| (1..=max_files).contains(&(rows.len() as u64)))
        .ok_or(Error::Integrity("PCB 전송 파일 개수가 올바르지 않습니다."))?;
    let sealed = upload["status"] == "sealed";
    let originals = if sealed
    {
        files.len()
    }
    else
    {
        0
    };
    if !limits["formats"].as_array().is_some_and(|formats| formats.contains(&upload["format"]))
        || ((format.starts_with("vendor_") || format == "odbpp_zip") && files.len() != 1)
        || upload["source_files"].as_array().map_or(0, Vec::len) != originals
    {
        return Err(Error::Integrity("PCB 전송 형식 또는 봉인 파일 수가 다릅니다."));
    }
    let root = root.canonicalize()?;
    let prefix = prefix(&root, id)?;
    let mut names = BTreeSet::new();
    let mut remaining = limits["source_and_report_bytes"].as_u64().unwrap_or_default();
    let mut rows = Vec::with_capacity(files.len());
    for (index, file) in files.iter().enumerate()
    {
        let name = file["path"].as_str().filter(|name| (1..=120).contains(&name.chars().count()) && !name.contains('/'))
            .ok_or(Error::Integrity("PCB 원문 파일 이름이 올바르지 않습니다."))?;
        let bytes = file["bytes"].as_u64().filter(|size| (1..=remaining).contains(size))
            .ok_or(Error::Integrity("PCB 원문의 선언 크기가 허용 범위를 벗어났습니다."))?;
        remaining -= bytes;
        let received = file["received"].as_u64().filter(|size| *size <= bytes)
            .ok_or(Error::Integrity("PCB 접수량이 선언한 크기를 넘었습니다."))?;
        let count = file["chunks"].as_array().map_or(0, Vec::len);
        if !file["sha256"].as_str().is_some_and(crate::archive::valid_digest) || crate::archive::validate_path(name).is_err()
            || !names.insert(name.nfc().case_fold().collect::<String>()) || (desktop && count != 0)
        {
            return Err(Error::Integrity("PCB 파일 이름, 해시 또는 조각 목록이 다릅니다."));
        }
        let raw = chunks(&root, &prefix, id, index, file, ledger)?;
        if !desktop && (received != raw.len() as u64 || (received == bytes && file["sha256"] != sha256(&raw)))
        {
            return Err(Error::Integrity("조합한 PCB 원문과 등록한 길이 또는 해시가 다릅니다."));
        }
        if sealed
        {
            let source = &upload["source_files"][index];
            let artifact = &source["artifact"];
            if received != bytes || source["path"] != name || artifact["bytes"] != bytes || artifact["sha256"] != file["sha256"]
                || (read(&root, &format!("{prefix}/raw/{name}"), artifact, bytes)? != raw && !desktop)
            {
                return Err(Error::Integrity("봉인한 PCB 원문과 전송 파일이 다릅니다."));
            }
        }
        rows.push(json!({"path":name, "bytes":bytes, "received":received, "sha256":file["sha256"],
            "complete":received == bytes, "chunks":count}));
    }
    Ok(rows)
}
