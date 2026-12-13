//! @brief Gerber Job의 원래 JSON, 파일명 순서와 실제 Gerber·XNC의 역할을 검증한다.

use super::{gerber, source_text, xnc};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

const MAX_DEPTH: usize = 32;
const MAX_ITEMS: usize = 200_000;
const MAX_NAME: usize = 120;
const MAX_TEXT: usize = 8192;
const REPORT_LIMIT: Error = Error::Resource("Gerber Job과 참조 자료의 보고서 바이트 상한을 초과했습니다.");

/// @brief 외부 경로를 읽지 않고 Job이 지목한 봉인 파일의 기하와 속성만 보고한다.
pub(super) fn read(files: &[(&str,&[u8])], limit: usize) -> Result<Vec<Value>>
{
    let indices: Vec<_> = files.iter().copied().filter(|(name,_)| name.ends_with(".gbrjob")).collect();
    let [(name,raw)] = indices.as_slice() else
    {
        return Err(Error::Schema("Gerber Job 원문 파일 하나가 필요합니다."));
    };
    let job = index(source_text(raw)?)?;
    let entries = job["FilesAttributes"].as_array().ok_or(Error::Schema("Gerber Job의 파일 목록이 필요합니다."))?;
    let mut available = BTreeMap::new();
    for &(path, bytes) in files
    {
        if available.insert(path, bytes).is_some()
        {
            return Err(Error::Schema("Gerber Job에 같은 이름으로 선언한 원문이 둘 이상입니다."));
        }
    }
    let declared = references(name,entries,&available)?;
    let mut records = Vec::with_capacity(declared.len()+1);
    let mut used = packed_size(name,&job,limit)?;
    for (path,entry,raw) in declared
    {
        let text = source_text(raw)?;
        let remaining = limit.checked_sub(used).ok_or(REPORT_LIMIT)?;
        let document = if text.trim_start().starts_with("M48")
        {
            xnc::read(text,remaining)?
        }
        else
        {
            gerber::read(text,remaining)?
        };
        check_roles(entry,&document)?;
        used += packed_size(path,&document,remaining)?;
        records.push(json!({"path":path,"data":document}));
    }
    let result = json!({"schema":"rfad.gerber-job-read/0.1","job":job,"losses":[],"manufacturing_values_inferred":false});
    records.insert(0,json!({"path":name,"data":result}));
    Ok(records)
}

fn index(text: &str) -> Result<Value>
{
    check_depth(text)?;
    let value = crate::protocol::unique_json(text.as_bytes())?;
    let mut pending = vec![&value];
    let mut items = 0;
    while let Some(item) = pending.pop()
    {
        items += 1;
        match item
        {
            Value::Object(values) =>
            {
                items += values.len();
                if values.keys().any(|key| key.chars().count() > MAX_TEXT)
                {
                    return Err(Error::Resource("Gerber Job의 필드명 상한을 초과했습니다."));
                }
                pending.extend(values.values());
            }
            Value::Array(values) => pending.extend(values),
            Value::String(text) if text.chars().count() > MAX_TEXT =>
                return Err(Error::Resource("Gerber Job의 문자열 상한을 초과했습니다.")),
            _ => ()
        }
        if items > MAX_ITEMS
        {
            return Err(Error::Resource("Gerber Job의 항목 수 상한을 초과했습니다."));
        }
    }
    Ok(value)
}

/// @brief 인용하지 않은 JSON 구분자의 수와 깊이를 제한하여 구조를 만들기 전에 검사한다.
fn check_depth(text: &str) -> Result<()>
{
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut symbols = 0usize;
    for byte in text.bytes()
    {
        if quoted
        {
            if escaped
            {
                escaped = false;
            }
            else if byte == b'\\'
            {
                escaped = true;
            }
            else if byte == b'"'
            {
                quoted = false;
            }
            continue;
        }
        match byte
        {
            b'"' => quoted = true,
            b'[' | b'{' =>
            {
                depth += 1;
                symbols += 1;
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            b',' | b':' => symbols += 1,
            _ => ()
        }
        if depth > MAX_DEPTH || symbols > MAX_ITEMS*2
        {
            return Err(Error::Resource("Gerber Job의 깊이 또는 구조 항목 수 상한을 초과했습니다."));
        }
    }
    Ok(())
}

/// @brief 중복과 외부 참조를 거부하며 선언 순서와 실제 Job 순서를 각각 원문대로 보존한다.
fn references<'a>(index_name: &str, entries: &'a [Value], files: &BTreeMap<&str,&'a [u8]>)
    -> Result<Vec<(&'a str,&'a Value,&'a [u8])>>
{
    if !(1..=40).contains(&entries.len())
    {
        return Err(Error::Schema("Gerber Job의 상대 파일 목록은 1~40개여야 합니다."));
    }
    let mut seen = BTreeSet::from([filename_key(index_name)?]);
    let mut result = Vec::with_capacity(entries.len());
    for entry in entries
    {
        let path = entry["Path"].as_str().ok_or(Error::Schema("Gerber Job의 파일에 상대 이름이 필요합니다."))?;
        if !seen.insert(filename_key(path)?)
        {
            return Err(Error::Schema("Gerber Job에 중복 파일명이나 자기 참조가 있습니다."));
        }
        let raw = files.get(path).ok_or(Error::Schema("Gerber Job이 참조한 봉인 원문 파일이 없습니다."))?;
        result.push((path,entry,*raw));
    }
    if files.len() != seen.len()
    {
        return Err(Error::Unsupported("Gerber Job에서 참조하지 않은 원문이 함께 선언됐습니다."));
    }
    Ok(result)
}

fn filename_key(name: &str) -> Result<String>
{
    if !(1..=MAX_NAME).contains(&name.chars().count()) || name.contains('/')
    {
        return Err(Error::Schema("Gerber Job의 파일명은 유효한 단일 상대 이름이어야 합니다."));
    }
    crate::archive::validate_path(name)?;
    Ok(name.nfc().case_fold().collect())
}

/// @brief Job의 명시 역할을 실제 X2 태그와 대조하고 제조 속성을 추정하지 않는다.
fn check_roles(entry: &Value, source: &Value) -> Result<()>
{
    let tags = &source["file_attributes"];
    for key in ["FileFunction","FilePolarity"]
    {
        let expected = &entry[key];
        if expected.is_null()
        {
            continue;
        }
        let expected = expected.as_str().filter(|value| !value.is_empty())
            .ok_or(Error::Schema("Gerber Job의 파일 역할과 이미지 극성은 문자열이어야 합니다."))?;
        let tag_name = format!(".{key}");
        let Some(tag) = tags[&tag_name].as_array() else
        {
            if key == "FilePolarity" && source["schema"] == "rfad.xnc-read/0.1"
            {
                continue;
            }
            return Err(Error::Conflict("Gerber Job의 명시 역할 또는 이미지 극성을 원문 속성에서 확인할 수 없습니다."));
        };
        if !expected.split(',').map(str::trim).eq(tag.iter().map(|field| field.as_str().unwrap_or("").trim()))
        {
            return Err(Error::Conflict("Gerber Job의 명시 역할 또는 이미지 극성이 실제 원문과 다릅니다."));
        }
    }
    Ok(())
}

fn packed_size(name: &str, value: &Value, limit: usize) -> Result<usize>
{
    let bytes = canonical_bytes(value)?.len()+name.len();
    if bytes > limit
    {
        return Err(REPORT_LIMIT);
    }
    Ok(bytes)
}
