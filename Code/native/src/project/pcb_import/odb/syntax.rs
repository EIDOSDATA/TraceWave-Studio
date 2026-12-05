//! @brief ODB++ matrix와 제조 멤버의 공통 토큰·단위·순번 규칙을 해석한다.

use super::folded;
use std::collections::BTreeMap;

pub(super) type Fields<'a> = BTreeMap<&'a str,Option<&'a str>>;

pub(super) struct Layer<'a>
{
    pub name: String,
    pub context: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub polarity: Option<&'a str>,
    pub fields: Fields<'a>,
}

/// @brief 한 보드의 원래 matrix 순서와 확인 가능한 층 속성을 보존한다.
pub(super) fn layers(matrix: &str) -> Vec<Layer<'_>>
{
    blocks(matrix,"LAYER").into_iter().map(|fields| {
        Layer {name:get(&fields,"NAME").map(folded).unwrap_or_default(),context:get(&fields,"CONTEXT"),
            kind:get(&fields,"TYPE"),polarity:get(&fields,"POLARITY"),fields}
    }).collect()
}

/// @brief 닫힌 속성 블록에서 중복 속성의 값을 미확정으로 둔다.
pub(super) fn blocks<'a>(text: &'a str, opcode: &str) -> Vec<Fields<'a>>
{
    let mut current = None;
    let mut output = Vec::new();
    for raw in text.lines()
    {
        let line = raw.trim();
        if line.strip_prefix(opcode).is_some_and(|tail| tail.trim() == "{")
        {
            current = Some(Fields::new());
        }
        else if line == "}"
        {
            if let Some(fields) = current.take()
            {
                output.push(fields);
            }
        }
        else if line.contains(['{','}'])
        {
            current = None;
        }
        else if let Some(fields) = current.as_mut() && let Some((key,value)) = line.split_once('=')
        {
            fields.entry(key).and_modify(|value| *value = None).or_insert(Some(value));
        }
    }
    output
}

pub(super) fn get<'a>(fields: &Fields<'a>, key: &str) -> Option<&'a str>
{
    fields.get(key).copied().flatten()
}

pub(super) fn reference_index(value: &str) -> Option<usize>
{
    if value.len() > 8 || !decimal_integer(value)
    {
        return None;
    }
    value.parse().ok()
}

pub(super) fn decimal_integer(value: &str) -> bool
{
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub(super) fn decimal(value: &str) -> bool
{
    value.split_once('.').map_or_else(|| decimal_integer(value),|(a,b)| decimal_integer(a) && decimal_integer(b))
}

pub(super) fn words(line: &str) -> Vec<&str>
{
    line.split(';').next().unwrap_or_default().split_whitespace().collect()
}

pub(super) fn rows(text: &str) -> impl Iterator<Item=Vec<&str>>
{
    text.lines().map(words).filter(|row| row.first().is_some_and(|opcode| !opcode.starts_with('#')))
}

pub(super) fn feature_polarity(opcode: &str) -> Option<usize>
{
    match opcode
    {
        "L" => Some(6),
        "A" => Some(8),
        "P" => Some(4),
        "S" => Some(1),
        "T" | "B" => Some(5),
        _ => None,
    }
}

pub(super) fn known_feature_metadata(opcode: &str) -> bool
{
    opcode.starts_with(['@','&']) || matches!(opcode,"F" | "OB" | "OS" | "OC" | "OE" | "SE")
}
