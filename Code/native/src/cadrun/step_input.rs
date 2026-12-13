//! @brief 저장 개정에 봉인된 외부 STEP을 작업자 스테이징에 정확한 바이트로 옮긴다.

use super::{Error, Result, Value, Uuid, fs, read_limited, sha256};
use crate::physical_setup::KEY;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SOURCE_LIMIT: usize = 48 * 1024;

/// @brief 선택한 파일에서 최대 한도만큼 읽고 공개 STEP 검토와 같은 청크·이름 규칙을 적용한다.
/// @details 3,072바이트 단위로 인코딩하면 마지막 청크에만 패딩이 붙고 각 청크는 최대 4,096자다.
pub(crate) fn selected_step(path: &Path) -> Result<(Value, Vec<u8>)>
{
    let name = path.file_name().and_then(|name| name.to_str())
        .ok_or(Error::Schema("선택한 STEP 파일의 이름을 읽을 수 없습니다."))?;
    if !path.is_file()
    {
        return Err(Error::MissingArtifact("선택한 STEP 원본 파일을 찾을 수 없습니다."));
    }
    let bytes = read_limited(path, SOURCE_LIMIT as u64)?;
    let chunks = bytes.chunks(3072).map(|chunk| Value::String(STANDARD.encode(chunk))).collect();
    prepare(&Value::String(name.to_owned()), &Value::Array(chunks))
}

/// @brief 원본의 파일 이름, 바이트 수와 SHA-256을 검증하고 자체 포함 STEP만 허용한다.
pub(super) fn decode(source: &Value) -> Result<Vec<u8>>
{
    let bytes = source_bytes(source)?;
    if source["sha256"] != sha256(&bytes)
    {
        return Err(Error::Integrity("저장한 외부 STEP 원본의 SHA-256이 다릅니다."));
    }
    check_exchange(&bytes)?;
    Ok(bytes)
}

/// @brief 새로 제출한 STEP 원본의 검토 사본과 실제 바이트를 함께 고정한다.
pub(super) fn prepare(name: &Value, chunks: &Value) -> Result<(Value, Vec<u8>)>
{
    let mut source = serde_json::json!({"name":name,"chunks":chunks});
    let bytes = source_bytes(&source)?;
    check_exchange(&bytes)?;
    source["sha256"] = serde_json::json!(sha256(&bytes));
    Ok((source, bytes))
}

fn source_bytes(source: &Value) -> Result<Vec<u8>>
{
    source["name"].as_str().filter(|name| {
        name.chars().count() <= 128 && !name.chars().any(|ch| ch.is_control() || matches!(ch,'/' | '\\' | ':'))
            && {let lower = name.to_ascii_lowercase(); lower.ends_with(".step") || lower.ends_with(".stp")}
    }).ok_or(Error::Schema("외부 STEP의 원래 파일 이름이 필요합니다."))?;
    let chunks = source["chunks"].as_array().filter(|chunks| (1..=16).contains(&chunks.len()))
        .ok_or(Error::Resource("외부 STEP 원본 청크는 1~16개여야 합니다."))?;
    let mut encoded = String::new();
    for chunk in chunks
    {
        encoded.push_str(chunk.as_str().filter(|value| value.len() <= 4096)
            .ok_or(Error::Resource("외부 STEP 원본 청크가 상한을 넘었습니다."))?);
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| Error::Schema("외부 STEP 원본에 정규 base64 바이트가 필요합니다."))?;
    if bytes.is_empty() || bytes.len() > SOURCE_LIMIT
    {
        return Err(Error::Resource("외부 STEP 바이트는 최대 48 KiB입니다."));
    }
    Ok(bytes)
}

/// @brief 프로젝트에서 보존한 모든 외부 STEP의 크기 합을 검사한다.
pub(super) fn check_sources(setup: &Value) -> Result<()>
{
    let parts = setup["parts"].as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Resource("설치 시나리오의 외부 물체 목록 상한을 초과했습니다."))?;
    let mut total = 0;
    for part in parts.iter().filter(|part| part["kind"] == "step")
    {
        total += decode(&part["step"])?.len();
        if total > SOURCE_LIMIT
        {
            return Err(Error::Resource("프로젝트의 외부 STEP 원본 전체는 최대 48 KiB입니다."));
        }
    }
    Ok(())
}

pub(super) fn stage(folder: &Path, document: &Value, projected: &Value) -> Result<()>
{
    for part in staged_sources(projected)?
    {
        let source = document["extensions"][KEY]["parts"].as_array().into_iter().flatten()
            .find(|row| row["id"] == part["id"]).ok_or(Error::Integrity("배치할 외부 STEP 원본이 없습니다."))?;
        let bytes = decode(&source["step"])?;
        check_reference(part,&bytes)?;
        let path = staged_path(folder,part)?;
        fs::create_dir_all(path.parent().expect("외부 STEP 작업 경로가 필요합니다."))?;
        fs::write(path,bytes)?;
    }
    Ok(())
}

pub(super) fn verify_stage(folder: &Path, projected: &Value) -> Result<()>
{
    for part in staged_sources(projected)?
    {
        let bytes = read_limited(&staged_path(folder,part)?,SOURCE_LIMIT as u64)?;
        check_reference(part,&bytes)?;
    }
    Ok(())
}

/// @brief OCCT가 보고한 원본 사본, 길이 단위 및 환산을 접수한 파일과 대조한다.
pub(super) fn check_report(projected: &Value, report: &Value) -> Result<()>
{
    let included: Vec<_> = included(projected).collect();
    let received = report["environment_sources"].as_array().map_or(&[][..],Vec::as_slice);
    if included.len() != received.len() || included.iter().zip(received).any(|(expected,actual)| {
        expected["id"] != actual["id"] || expected["source_step"]["sha256"] != actual["sha256"]
            || expected["source_step"]["bytes"] != actual["bytes"]
            || expected["instance_offsets"].as_array().map_or(&[][..], Vec::as_slice)
                != actual["instance_offsets"].as_array().map_or(&[][..], Vec::as_slice)
            || expected["instance_replacements"] != actual["instance_replacements"]
            || expected["replacement_sources"] != actual["replacement_sources"]
            || !valid_length_units(actual)
    })
    {
        return Err(Error::Integrity("외부 STEP의 소비한 바이트, 길이 단위 또는 mm 환산이 다릅니다."));
    }
    Ok(())
}

/// @brief 단일 단위의 환산값 또는 혼합 조립의 두 길이 환산값을 대조한다.
pub(super) fn valid_length_units(inspection: &Value) -> bool
{
    match (inspection["source_length_unit"].as_str(), inspection["source_to_mm"].as_f64())
    {
        (Some("mm"), Some(1.0)) | (Some("inch"), Some(25.4)) => inspection.get("source_units_to_mm").is_none(),
        (Some("mixed"), None) => inspection.get("source_to_mm") == Some(&Value::Null)
            && inspection["source_units_to_mm"] == serde_json::json!({"mm":1.0,"inch":25.4}),
        _ => false,
    }
}

fn included(projected: &Value) -> impl Iterator<Item = &Value>
{
    projected["environment_parts"].as_array().into_iter().flatten().filter(|item| item["kind"] == "step")
}

/// @brief 표시 몸체와 교체에만 쓰는 외부 원본을 ID별로 한 번씩 복사한다.
fn staged_sources(projected: &Value) -> Result<Vec<&Value>>
{
    let mut sources = BTreeMap::new();
    for entry in included(projected).flat_map(|part| std::iter::once(part)
        .chain(part["replacement_sources"].as_array().into_iter().flatten()))
    {
        let id = entry["id"].as_str().ok_or(Error::Schema("외부 STEP 작업 사본의 ID가 필요합니다."))?;
        if let Some(previous) = sources.insert(id, entry)
            && previous["source_step"] != entry["source_step"]
        {
            return Err(Error::Integrity("하나의 외부 STEP ID에 원본 해시나 바이트 수가 다릅니다."));
        }
    }
    Ok(sources.into_values().collect())
}

fn check_reference(projected: &Value, bytes: &[u8]) -> Result<()>
{
    if projected["source_step"]["sha256"] != sha256(bytes)
        || projected["source_step"]["bytes"].as_u64() != Some(bytes.len() as u64)
    {
        return Err(Error::Integrity("외부 STEP 작업 사본이 저장 원본과 다릅니다."));
    }
    Ok(())
}

fn staged_path(folder: &Path, part: &Value) -> Result<PathBuf>
{
    let id = part["id"].as_str().and_then(|value| Uuid::parse_str(value).ok())
        .filter(|id| part["id"] == id.to_string()).ok_or(Error::Schema("외부 STEP의 정규 UUID가 필요합니다."))?;
    Ok(folder.join("external").join(format!("{id}.step")))
}

/// @brief 주석과 인용 문자열 밖의 교환 섹션과 외부 참조를 검사한다.
fn check_exchange(bytes: &[u8]) -> Result<()>
{
    if !bytes.iter().all(|byte| matches!(byte,b'\t' | b'\r' | b'\n' | b' '..=b'~'))
    {
        return Err(Error::Schema("외부 STEP에는 ASCII Part 21 바이트가 필요합니다."));
    }
    let mut tokens = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len()
    {
        match bytes[index..]
        {
            [b'/',b'*',..] =>
            {
                let end = bytes[index+2..].windows(2).position(|chunk| chunk == b"*/")
                    .ok_or(Error::Schema("외부 STEP의 주석이 닫히지 않았습니다."))?;
                tokens.push(' ');
                index += end+4;
            }
            [b'\'',..] =>
            {
                tokens.push(' ');
                index += 1;
                loop
                {
                    let remainder = bytes.get(index..).ok_or(Error::Schema("외부 STEP의 문자열이 닫히지 않았습니다."))?;
                    let end = remainder.iter().position(|byte| *byte == b'\'')
                        .ok_or(Error::Schema("외부 STEP의 문자열이 닫히지 않았습니다."))?;
                    index += end+1;
                    if bytes.get(index) != Some(&b'\'')
                    {
                        break;
                    }
                    index += 1;
                }
            }
            [byte,..] =>
            {
                tokens.push(char::from(byte.to_ascii_uppercase()));
                index += 1;
            }
            [] => break,
        }
    }
    let plain = tokens.trim();
    let sections = plain.split(';').map(str::trim);
    let forbidden = plain.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|token| token.starts_with("EXTERNAL") || matches!(token,"ANCHOR" | "REFERENCE" | "SIGNATURE" | "DOCUMENT_FILE" | "DRAUGHTING_MODEL"));
    if !plain.starts_with("ISO-10303-21;") || !plain.ends_with("END-ISO-10303-21;")
        || sections.filter(|entry| *entry == "DATA").count() != 1 || forbidden || plain.contains('@')
    {
        return Err(Error::Unsupported("외부 의존성 없는 단일 DATA의 STEP만 지원합니다."));
    }
    Ok(())
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn step_container_distinguishes_text_from_external_references()
    {
        let accepted = b"ISO-10303-21;HEADER;FILE_DESCRIPTION(('REFERENCE; @ with ''quotation'''),'2;1');ENDSEC;\n\
            /* EXTERNAL_SOURCE, DATA; */ DATA;#1=PRODUCT('ANCHOR',$,$,());ENDSEC;END-ISO-10303-21;";
        assert!(check_exchange(accepted).is_ok());
        let second_section = b"ISO-10303-21;HEADER;ENDSEC;DATA;ENDSEC;DATA;ENDSEC;END-ISO-10303-21;";
        assert!(matches!(check_exchange(second_section),Err(Error::Unsupported(_))));
        let dependency = b"ISO-10303-21;HEADER;ENDSEC;DATA;#1=EXTERNAL_SOURCE('remote');ENDSEC;END-ISO-10303-21;";
        assert!(matches!(check_exchange(dependency),Err(Error::Unsupported(_))));
        let incomplete = b"ISO-10303-21;HEADER;/* DATA;END-ISO-10303-21;";
        assert!(matches!(check_exchange(incomplete),Err(Error::Schema(_))));
    }
}
