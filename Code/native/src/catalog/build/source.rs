//! @brief 원문 패키지의 경계, 크기, 해시와 실제 JSON 관측 스트림을 검사한다.

use super::super::valid_digest;
use crate::{Error, Result, canonical::sha256, protocol::unique_json};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(super) const MANIFEST: &str = "catalog/file_manifest.json";
const MAX_JSON: u64 = 128 * 1024 * 1024;
const MAX_RECORD: u64 = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct Manifest
{
    schema: String,
    files: Vec<FileEntry>,
}

#[derive(Clone, Deserialize)]
pub(super) struct FileEntry
{
    path: String,
    pub(super) bytes: u64,
    pub(super) sha256: String,
}

#[derive(PartialEq)]
struct Signature
{
    bytes: u64,
    modified: SystemTime,
    file_id: (u64,u64),
}

impl Signature
{
    fn read(file: &File) -> Result<Self>
    {
        let metadata = file.metadata()?;
        Ok(Self {bytes:metadata.len(),modified:metadata.modified()?,file_id:file_identity(file)?})
    }
}

struct Verified
{
    absolute: PathBuf,
    signature: Signature,
}

/// @brief 입력 패키지와 파일별 검증 결과를 같은 구축 수명 동안 유지한다.
pub(super) struct Package
{
    pub(super) root: PathBuf,
    pub(super) manifest_sha256: String,
    pub(super) files: BTreeMap<String, FileEntry>,
    verified: BTreeMap<String, Verified>,
}

impl Package
{
    pub(super) fn open(root: &Path) -> Result<Self>
    {
        let root = root.canonicalize()?;
        if !root.is_dir()
        {
            return Err(Error::Schema("공개 카탈로그 원문 폴더가 필요합니다."));
        }
        let raw = bounded(&package_path(&root,MANIFEST)?,MAX_JSON)?;
        let manifest: Manifest = serde_json::from_value(parse(&raw)?)?;
        if manifest.schema != "rfad.reference.file-manifest/1"
        {
            return Err(Error::Version("지원하지 않는 원문 파일 명세입니다."));
        }
        if manifest.files.is_empty()
        {
            return Err(Error::Schema("파일 명세가 비어 있습니다."));
        }
        let mut files = BTreeMap::new();
        for entry in manifest.files
        {
            let path = entry.path.clone();
            package_path(&root,&path)?;
            if !valid_digest(&entry.sha256) || files.insert(path,entry).is_some()
            {
                return Err(Error::Schema("파일 명세의 경로가 중복되거나 원문 해시가 잘못됐습니다."));
            }
        }
        Ok(Self {root,manifest_sha256:sha256(&raw),files,verified:BTreeMap::new()})
    }

    pub(super) fn file(&mut self, relative: &str) -> Result<&FileEntry>
    {
        if !self.verified.contains_key(relative)
        {
            let entry = self.files.get(relative).ok_or(Error::Integrity("파일이 패키지 명세에 없습니다."))?;
            let absolute = package_path(&self.root,relative)?;
            let mut file = File::open(&absolute)?;
            let signature = Signature::read(&file)?;
            if signature.bytes != entry.bytes || digest(&mut file)? != entry.sha256
            {
                return Err(Error::Integrity("원문 파일의 크기 또는 SHA-256이 일치하지 않습니다."));
            }
            if Signature::read(&file)? != signature || Signature::read(&File::open(&absolute)?)? != signature
            {
                return Err(Error::Conflict("검증 중 원문 파일이 변경되었습니다."));
            }
            self.verified.insert(relative.to_owned(),Verified {absolute,signature});
        }
        Ok(&self.files[relative])
    }

    pub(super) fn json(&mut self, relative: &str, limit: u64) -> Result<Value>
    {
        let sha256_expected = self.file(relative)?.sha256.clone();
        let absolute = &self.verified[relative].absolute;
        let raw = bounded(absolute,limit.min(MAX_JSON))?;
        if sha256(&raw) != sha256_expected
        {
            return Err(Error::Integrity("읽는 중 검증한 원문 JSON이 변경되었습니다."));
        }
        parse(&raw)
    }

    pub(super) fn records(&mut self, partition: &Value, mut consume: impl FnMut(Value, &mut Self) -> Result<()>) -> Result<u64>
    {
        let relative = text(&partition["path"])?;
        let publisher = partition["publisher"].as_str().ok_or(Error::Schema("관측 분할의 공개 업체 문자열이 필요합니다."))?;
        let expected_count = partition["records"].as_u64().ok_or(Error::Schema("관측 분할의 행수는 음수가 아닌 정수여야 합니다."))?;
        let entry = self.file(relative)?.clone();
        if partition["sha256"] != entry.sha256 || partition["bytes"] != entry.bytes
        {
            return Err(Error::Integrity("관측 분할과 파일 명세가 서로 다릅니다."));
        }
        let file = File::open(&self.verified[relative].absolute)?;
        let mut reader = BufReader::new(file);
        let mut raw = Vec::new();
        let mut count = 0;
        let mut hash = Sha256::new();
        loop
        {
            raw.clear();
            let consumed = (&mut reader).take(MAX_RECORD+1).read_until(b'\n',&mut raw)?;
            if consumed == 0
            {
                break;
            }
            if consumed as u64 > MAX_RECORD
            {
                return Err(Error::Resource("관측 한 행의 크기 상한을 초과했습니다."));
            }
            hash.update(&raw);
            let record = parse(&raw)?;
            if record["manufacturer"] != publisher
            {
                return Err(Error::Schema("관측의 공개 업체와 분할이 일치하지 않습니다."));
            }
            consume(record,self)?;
            count += 1;
        }
        if format!("{:x}",hash.finalize()) != entry.sha256 || count != expected_count
        {
            return Err(Error::Integrity("관측 분할의 실제 해시 또는 행수가 일치하지 않습니다."));
        }
        Ok(count)
    }

    /// @brief 출력의 교체 전에 사용한 원문과 명세가 처음의 파일인지 확인한다.
    pub(super) fn verify_unchanged(&self) -> Result<()>
    {
        if file_digest(&package_path(&self.root,MANIFEST)?)? != self.manifest_sha256
        {
            return Err(Error::Conflict("구축 중 원문 파일 명세가 변경되었습니다."));
        }
        for (relative,verified) in &self.verified
        {
            let absolute = package_path(&self.root,relative)?;
            let file = File::open(&absolute)?;
            if absolute != verified.absolute || Signature::read(&file)? != verified.signature
            {
                return Err(Error::Conflict("구축 중 소비한 원문 파일이 변경되었습니다."));
            }
        }
        Ok(())
    }

    pub(super) fn refuse_shared_output(&self, output: &Path) -> Result<()>
    {
        if !output.is_file()
        {
            return Ok(());
        }
        let output_identity = file_identity(&File::open(output)?)?;
        for relative in self.files.keys().map(String::as_str).chain([MANIFEST])
        {
            let input_path = package_path(&self.root,relative)?;
            if input_path.is_file() && file_identity(&File::open(input_path)?)? == output_identity
            {
                return Err(Error::Conflict("출력이 카탈로그 원문과 같은 파일을 참조합니다."));
            }
        }
        Ok(())
    }
}

pub(super) fn text(value: &Value) -> Result<&str>
{
    value.as_str().filter(|value| !value.is_empty()).ok_or(Error::Schema("비어 있지 않은 카탈로그 문자열이 필요합니다."))
}

fn parse(raw: &[u8]) -> Result<Value>
{
    unique_json(raw.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(raw))
}

fn bounded(path: &Path, limit: u64) -> Result<Vec<u8>>
{
    let mut raw = Vec::new();
    File::open(path)?.take(limit+1).read_to_end(&mut raw)?;
    if raw.len() as u64 > limit
    {
        return Err(Error::Resource("원문 JSON 한 파일의 크기 상한을 초과했습니다."));
    }
    Ok(raw)
}

/// @brief 파일이 없는 부모도 해소된 기존 조상에 연결하며 심볼릭 링크의 실제 경로를 사용한다.
pub(super) fn resolved(path: &Path) -> Result<PathBuf>
{
    let mut suffix = Vec::new();
    let mut cursor = path;
    let base = loop
    {
        match cursor.canonicalize()
        {
            Ok(base) => break base,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound =>
            {
                if fs::symlink_metadata(cursor).is_ok()
                {
                    return Err(Error::Conflict("대상이 없는 심볼릭 링크를 사용할 수 없습니다."));
                }
                suffix.push(cursor.file_name().ok_or(Error::Schema("카탈로그 경로의 마지막 이름이 필요합니다."))?);
                cursor = cursor.parent().ok_or(Error::Schema("카탈로그 경로의 상위 폴더가 필요합니다."))?;
            }
            Err(error) => return Err(error.into()),
        }
    };
    Ok(suffix.into_iter().rev().fold(base,|path,name| path.join(name)))
}

fn package_path(root: &Path, relative: &str) -> Result<PathBuf>
{
    let relative = relative.replace('\\',"/");
    if relative.split('/').any(|part| part.is_empty() || matches!(part,"." | "..") || part.contains(['\0',':']))
    {
        return Err(Error::Schema("원문 경로는 패키지 내부의 상대 경로여야 합니다."));
    }
    let path = resolved(&root.join(relative))?;
    if !path.starts_with(root) || path == root
    {
        return Err(Error::Conflict("원문 경로가 패키지 밖을 가리킵니다."));
    }
    Ok(path)
}

fn digest(reader: &mut impl Read) -> Result<String>
{
    let mut hash = Sha256::new();
    let mut buffer = [0_u8;64*1024];
    loop
    {
        let count = reader.read(&mut buffer)?;
        if count == 0
        {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}",hash.finalize()))
}

pub(super) fn file_digest(file: &Path) -> Result<String>
{
    digest(&mut File::open(file)?)
}

#[cfg(unix)]
fn file_identity(file: &File) -> Result<(u64,u64)>
{
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((metadata.dev(),metadata.ino()))
}

#[cfg(windows)]
fn file_identity(file: &File) -> Result<(u64,u64)>
{
    use std::mem::MaybeUninit;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    let mut metadata = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // @brief 유효한 파일 핸들의 정보 구조체는 조회에 성공했을 때만 읽는다.
    if unsafe {GetFileInformationByHandle(file.as_raw_handle(),metadata.as_mut_ptr())} == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    let metadata = unsafe {metadata.assume_init()};
    let index = (u64::from(metadata.nFileIndexHigh) << 32) | u64::from(metadata.nFileIndexLow);
    Ok((u64::from(metadata.dwVolumeSerialNumber),index))
}

#[cfg(not(any(unix,windows)))]
fn file_identity(_file: &File) -> Result<(u64,u64)>
{
    Err(Error::Unsupported("카탈로그 원문 파일의 동일성을 확인할 수 없는 플랫폼입니다."))
}
