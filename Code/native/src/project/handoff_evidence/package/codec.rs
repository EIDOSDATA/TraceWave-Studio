//! @brief 인계 목록과 모든 파일의 길이·SHA-256을 확인한 ZIP만 반환한다.

use super::*;
use std::io::{Cursor, ErrorKind, Read, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const SNAPSHOT_LIMIT: u64 = 512 * 1024;

pub(super) fn pack(project: &Project, candidate: &Prepared) -> Result<Vec<u8>>
{
    if candidate.snapshot["artifact"]["bytes"].as_u64().is_none_or(|bytes| bytes == 0 || bytes > SNAPSHOT_LIMIT)
    {
        return Err(Error::Resource("인계 설계 원문은 최대 512 KiB입니다."));
    }
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).unix_permissions(0o644);
    archive.start_file(MANIFEST,options).map_err(zip_error)?;
    archive.write_all(&candidate.plan)?;
    for (name,reference) in &candidate.members.files
    {
        let raw = content(project,&candidate.members,reference)?;
        if raw.len() as u64 != reference.bytes || sha256(&raw) != reference.sha256
        {
            return Err(Error::Integrity("인계 원문의 실제 길이 또는 SHA-256이 검토와 다릅니다."));
        }
        archive.start_file(name,options).map_err(zip_error)?;
        archive.write_all(&raw)?;
    }
    let mut raw = archive.finish().map_err(zip_error)?.into_inner();
    if raw.len() as u64 > MAX_PACKAGE || candidate.preview["estimated_bytes"] != raw.len()
    {
        return Err(Error::Integrity("인계 ZIP의 실제 크기가 검토와 다릅니다."));
    }
    crate::archive::normalize_zip_version(&mut raw)?;
    verify(&raw,candidate)?;
    Ok(raw)
}

fn content<'a>(project: &Project, members: &'a Members, reference: &Reference) -> Result<std::borrow::Cow<'a,[u8]>>
{
    let uri = &reference.uri;
    if let Some(raw) = members.contents.get(uri)
    {
        return Ok(std::borrow::Cow::Borrowed(raw));
    }
    let relative = uri.strip_prefix("workspace/").ok_or(Error::Integrity("인계 원문이 작업 영역에 속하지 않습니다."))?;
    if let Some(run) = members.solver_runs.get(uri)
    {
        let artifact = json!({"uri":relative,"bytes":reference.bytes,"sha256":reference.sha256});
        return project.read_solver_output(*run,&artifact).map(std::borrow::Cow::Owned);
    }
    let path = project.root.join(relative);
    let metadata = fs::symlink_metadata(&path).map_err(source_io)?;
    if !metadata.file_type().is_file() || path.canonicalize().map_err(source_io)? != path
    {
        return Err(Error::Integrity("인계 원문은 소유 프로젝트의 일반 파일이어야 합니다."));
    }
    let bytes = read_limited(&path,reference.bytes).map_err(|error| match error
    {
        Error::Io(error) => source_io(error),
        Error::Resource(_) => Error::Integrity("인계 원문의 실제 길이가 검토를 초과했습니다."),
        other => other,
    })?;
    Ok(std::borrow::Cow::Owned(bytes))
}

fn source_io(error: std::io::Error) -> Error
{
    if error.kind() == ErrorKind::NotFound
    {
        return Error::MissingArtifact("검토한 인계 원문 파일을 찾을 수 없습니다.");
    }
    error.into()
}

/// @brief 발행 전에 ZIP 리더에서 봉인 manifest와 전체 사본을 다시 읽는다.
fn verify(raw: &[u8], candidate: &Prepared) -> Result<()>
{
    let mut archive = ZipArchive::new(Cursor::new(raw)).map_err(zip_error)?;
    if archive.len() != candidate.members.files.len()+1
    {
        return Err(Error::Integrity("인계 ZIP과 검토의 파일 수가 다릅니다."));
    }
    let first = Reference {uri:MANIFEST.to_owned(),bytes:candidate.plan.len() as u64,sha256:sha256(&candidate.plan)};
    for (index,expected) in std::iter::once(&first).chain(candidate.members.files.values()).enumerate()
    {
        let mut file = archive.by_index(index).map_err(zip_error)?;
        if file.name_raw() != expected.uri.as_bytes() || file.is_dir() || file.is_symlink() || file.encrypted()
            || file.compression() != CompressionMethod::Stored || file.size() != expected.bytes
            || file.compressed_size() != expected.bytes
            || file.unix_mode().is_some_and(|mode| !matches!(mode & 0o170000,0 | 0o100000))
        {
            return Err(Error::Integrity("인계 ZIP 파일의 구조가 검토와 다릅니다."));
        }
        let mut bytes = Vec::with_capacity(expected.bytes as usize);
        file.read_to_end(&mut bytes).map_err(|_| Error::Integrity("인계 ZIP에서 봉인 파일을 다시 읽을 수 없습니다."))?;
        if bytes.len() as u64 != expected.bytes || sha256(&bytes) != expected.sha256
        {
            return Err(Error::Integrity("인계 ZIP의 원래 파일 해시 또는 내용이 다릅니다."));
        }
    }
    Ok(())
}

fn zip_error(_: zip::result::ZipError) -> Error
{
    Error::Integrity("인계 ZIP의 파일 구조를 작성하거나 읽을 수 없습니다.")
}
