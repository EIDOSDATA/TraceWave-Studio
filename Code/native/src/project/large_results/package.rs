//! @brief 원래 대용량 결과와 출처의 공개 RFADRES 이관 파일을 스트리밍한다.

use super::{Kind, exact, name, source::Index};
use crate::{Error, Result, archive::valid_digest, canonical_bytes, physical_setup::identity};
use serde_json::{Value, json};
use sha2::{Digest,Sha256};
use std::io::{Read,Write};

const MAGIC: &[u8;8] = b"RFADRES\x01";
const MAX_HEADER: usize = 4096;
pub(super) const MAX_OVERHEAD: u64 = (MAGIC.len()+4+32+MAX_HEADER) as u64;

pub(super) struct Imported
{
    pub kind: Kind,
    pub name: String,
    pub source_name: String,
    pub origin: Value,
    pub index: Index,
}

/// @brief 이관 헤더의 출처와 SHA-256을 확인하고 원문 바이트만 대상 스트림에 쓴다.
pub(super) fn extract(input: &mut impl Read, destination: &mut impl Write, length: u64) -> Result<Imported>
{
    let mut magic = [0;MAGIC.len()];
    input.read_exact(&mut magic).map_err(|_| Error::Version("지원하는 대용량 결과 이관 형식이 아닙니다."))?;
    if &magic != MAGIC
    {
        return Err(Error::Version("지원하는 대용량 결과 이관 형식이 아닙니다."));
    }
    let mut encoded = [0;4];
    input.read_exact(&mut encoded).map_err(|_| Error::Schema("이관 파일의 머리말 길이가 없습니다."))?;
    let length_header = u32::from_be_bytes(encoded) as usize;
    if !(1..=MAX_HEADER).contains(&length_header)
    {
        return Err(Error::Resource("이관 파일 머리말이 지원 크기를 벗어났습니다."));
    }
    let mut raw = vec![0;length_header];
    let mut digest = [0;32];
    input.read_exact(&mut raw).and_then(|_| input.read_exact(&mut digest))
        .map_err(|_| Error::Integrity("이관 파일 머리말의 SHA-256이 다릅니다."))?;
    if digest[..] != Sha256::digest(&raw)[..]
    {
        return Err(Error::Integrity("이관 파일 머리말의 SHA-256이 다릅니다."));
    }
    let header: Value = serde_json::from_slice(&raw).map_err(|_| Error::Schema("이관 파일의 원본 출처를 읽을 수 없습니다."))?;
    let kind = validate(&header)?;
    if canonical_bytes(&header)? != raw
    {
        return Err(Error::Schema("이관 파일의 원본 출처가 정규 JSON이 아닙니다."));
    }
    let size = header["payload"]["bytes"].as_u64().expect("검증한 이관 원문의 길이입니다.");
    if length != (MAGIC.len()+4+32+length_header) as u64 + size
    {
        return Err(Error::Integrity("이관 파일이 선언한 길이와 실제 원문 길이가 다릅니다."));
    }
    let index = Index::copy(input,destination,size)?;
    if header["payload"]["sha256"] != index.sha256
    {
        return Err(Error::Integrity("이관할 결과의 원본 SHA-256이 다릅니다."));
    }
    Ok(Imported {kind,name:name(&header["name"])?.to_owned(),source_name:name(&header["source_name"])?.to_owned(),
        origin:header["origin"].clone(),index})
}

/// @brief 고정 헤더와 원문 내용을 같은 스트림에서 확인해 정확한 이관 해시를 계산한다.
pub(super) fn write(input: &mut impl Read, destination: &mut impl Write, header: &Value) -> Result<Value>
{
    validate(header)?;
    let raw = canonical_bytes(header)?;
    if raw.len() > MAX_HEADER
    {
        return Err(Error::Resource("이관 파일 머리말이 지원 크기를 초과했습니다."));
    }
    let mut whole = Hashed {destination,digest:Sha256::new()};
    whole.write_all(MAGIC)?;
    whole.write_all(&(raw.len() as u32).to_be_bytes())?;
    whole.write_all(&raw)?;
    whole.write_all(&Sha256::digest(&raw))?;
    let size = header["payload"]["bytes"].as_u64().expect("검증한 이관 원문의 길이입니다.");
    let index = Index::copy(input,&mut whole,size)?;
    if header["payload"]["sha256"] != index.sha256
    {
        return Err(Error::Integrity("이관할 결과의 원본 SHA-256이 다릅니다."));
    }
    Ok(json!({"sha256":format!("{:x}",whole.digest.finalize()),"bytes":size+(MAGIC.len()+4+32+raw.len()) as u64}))
}

fn validate(header: &Value) -> Result<Kind>
{
    if !exact(header,&["kind","name","source_name","origin","payload"]) || !exact(&header["origin"],&["project_id","revision_id"])
    {
        return Err(Error::Schema("이관 파일에 결과와 원래 프로젝트 및 개정 출처가 필요합니다."));
    }
    let kind = Kind::parse(&header["kind"])?;
    identity(&header["origin"]["project_id"])?;
    identity(&header["origin"]["revision_id"])?;
    for field in ["name","source_name"]
    {
        name(&header[field])?;
    }
    let data = &header["payload"];
    if !exact(data,&["bytes","sha256"])
        || data["bytes"].as_u64().is_none_or(|length| !(8..=kind.limit()).contains(&length))
        || data["sha256"].as_str().is_none_or(|hash| !valid_digest(hash))
    {
        return Err(Error::Integrity("이관 파일 원문의 길이 또는 SHA-256 선언이 다릅니다."));
    }
    Ok(kind)
}

struct Hashed<'a,W>
{
    destination: &'a mut W,
    digest: Sha256,
}

impl<W: Write> Write for Hashed<'_,W>
{
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize>
    {
        let count = self.destination.write(buffer)?;
        self.digest.update(&buffer[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()>
    {
        self.destination.flush()
    }
}
