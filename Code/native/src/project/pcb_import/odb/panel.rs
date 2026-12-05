//! @brief ODB++ 헤더의 원래 datum, 반복 배치와 보드 step 참조를 검수한다.

use super::*;
use serde::Serialize;

const BAD_HEADER: Error = Error::Schema("ODB++ 패널 헤더의 중복 또는 알 수 없는 항목이 있습니다.");
const INVALID_FIELDS: Error = Error::Schema("ODB++ 반복 배치의 형식과 방향을 확인하십시오.");

#[derive(Serialize)]
struct Repeat
{
    source_step: String,
    origin_mm: [f64;2],
    pitch_mm: [f64;2],
    count: [u64;2],
    angle_deg: f64,
    flip: bool,
    mirror: bool,
}

/// @brief 존재하는 단일 보드 step을 반복 참조할 때만 실제 패널 배열을 반환한다.
pub(super) fn inspect(archive: &mut Archive<'_>, root: &str, steps: &[String]) -> Result<(Vec<Value>,Vec<Value>)>
{
    let children: BTreeSet<_> = steps.iter().map(|step| folded(step)).collect();
    let mut repeated = BTreeSet::new();
    let mut panels = Vec::new();
    let mut errors = Vec::new();
    for step in steps
    {
        let member = format!("{root}{step}/stephdr");
        if !archive.has(&member)
        {
            continue;
        }
        let text = archive.read_text(&member)?;
        if !text.contains("STEP-REPEAT")
        {
            continue;
        }
        repeated.insert(folded(step));
        match parse(&text,&children)
        {
            Ok((datum,repeats)) => panels.push((step,datum,repeats)),
            Err(error) => errors.push(exclusion(step,error)),
        }
    }
    let mut result = Vec::new();
    for (step,datum,repeats) in panels
    {
        if repeats.iter().any(|row| repeated.contains(&row.source_step))
        {
            errors.push(exclusion(step,Error::Unsupported("중첩되거나 순환하는 반복 패널은 원문에서만 확인할 수 있습니다.")));
        }
        else
        {
            result.push(json!({"step":step,"datum_mm":datum,"repeats":repeats}));
        }
    }
    Ok((result,errors))
}

fn parse(text: &str, steps: &BTreeSet<String>) -> Result<([f64;2],Vec<Repeat>)>
{
    let (ordinary,blocks) = repeat_blocks(text)?;
    let properties = fields(&ordinary)?;
    let factor = properties.get("UNITS").and_then(|unit| scale(unit)).ok_or(Error::Schema("ODB++ step header의 단위를 확인하십시오."))?;
    let datum = xy(&properties,["X_DATUM","Y_DATUM"],factor)?;
    if blocks.len() > 64
    {
        return Err(Error::Resource("한 패널의 반복 배치 기록은 64개까지 지원합니다."));
    }
    if blocks.is_empty()
    {
        return Err(Error::Schema("반복 step 목록이 비어 있습니다."));
    }
    let result = blocks.into_iter().map(|block| parse_repeat(block,factor)).collect::<Result<Vec<_>>>()?;
    if result.iter().map(|row| row.count[0]*row.count[1]).sum::<u64>() > 256
    {
        return Err(Error::Resource("한 패널의 반복 보드는 256개까지 지원합니다."));
    }
    if result.iter().any(|row| !steps.contains(&row.source_step))
    {
        return Err(Error::Conflict("패널이 참조하는 보드 step이 원문에 없습니다."));
    }
    Ok((datum,result))
}

fn parse_repeat(text: &str, factor: f64) -> Result<Repeat>
{
    const KEYS: &[&str] = &["NAME","X","Y","DX","DY","NX","NY","ANGLE","FLIP","MIRROR"];
    let row = fields(text)?;
    if row.len() != KEYS.len() || KEYS.iter().any(|key| !row.contains_key(*key))
    {
        return Err(INVALID_FIELDS);
    }
    let source = row["NAME"];
    if !(1..=64).contains(&source.len()) || !source.as_bytes()[0].is_ascii_alphanumeric()
        || !source.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte,b'_' | b'.' | b'+' | b'-'))
    {
        return Err(INVALID_FIELDS);
    }
    let flip = direction(row["FLIP"])?;
    let mirror = direction(row["MIRROR"])?;
    let dimensions = ["NX","NY"].map(|key| row[key]);
    if dimensions.iter().any(|count| !(1..=3).contains(&count.len()) || !count.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(Error::Schema("ODB++ 패널 반복 횟수는 양의 정수여야 합니다."));
    }
    let count = dimensions.map(|item| item.parse::<u64>().expect("검증한 정규 반복 횟수"));
    if count.contains(&0) || count[0]*count[1] > 256
    {
        return Err(Error::Resource("한 배열의 패널 반복 횟수는 1~256개입니다."));
    }
    Ok(Repeat {source_step:folded(source),origin_mm:xy(&row,["X","Y"],factor)?,pitch_mm:xy(&row,["DX","DY"],factor)?,
        count,angle_deg:dimension(&row,"ANGLE",1.0)?,flip,mirror})
}

/// @brief 원래 개행 위치를 보존하고 직속 STEP-REPEAT 중괄호 블록과 바깥 필드를 구분한다.
fn repeat_blocks(mut text: &str) -> Result<(String,Vec<&str>)>
{
    let mut ordinary = String::new();
    let mut blocks = Vec::new();
    while !text.is_empty()
    {
        let line_end = text.find('\n').map_or(text.len(), |index| index+1);
        let line = &text[..line_end];
        if let Some(marker) = line.trim_start().strip_prefix("STEP-REPEAT")
            && (marker.trim_start().starts_with('{') || marker.trim().is_empty())
        {
            let start = line.len()-marker.len();
            let Some(body) = text[start..].trim_start().strip_prefix('{') else
            {
                return Err(BAD_HEADER);
            };
            let (block,rest) = body.split_once('}').ok_or(BAD_HEADER)?;
            if block.contains('{')
            {
                return Err(BAD_HEADER);
            }
            blocks.push(block);
            text = rest;
        }
        else
        {
            ordinary.push_str(line);
            text = &text[line_end..];
        }
    }
    Ok((ordinary,blocks))
}

fn fields(text: &str) -> Result<BTreeMap<&str,&str>>
{
    let mut result = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let (key,value) = line.split_once('=').ok_or(BAD_HEADER)?;
        if key.is_empty() || result.insert(key,value.trim()).is_some()
        {
            return Err(BAD_HEADER);
        }
    }
    Ok(result)
}

fn xy(values: &BTreeMap<&str,&str>, [x,y]: [&str;2], factor: f64) -> Result<[f64;2]>
{
    Ok([dimension(values,x,factor)?,dimension(values,y,factor)?])
}

fn dimension(values: &BTreeMap<&str,&str>, key: &str, factor: f64) -> Result<f64>
{
    let value = values.get(key).and_then(|value| value.parse::<f64>().ok())
        .ok_or(Error::Schema("ODB++ 패널의 원점, 간격 또는 각도가 누락됐습니다."))?*factor;
    if !value.is_finite() || value.abs() > 1e6
    {
        return Err(Error::Resource("ODB++ 패널 치수의 유한 범위를 확인하십시오."));
    }
    Ok(value)
}

fn direction(value: &str) -> Result<bool>
{
    match value
    {
        "YES" => Ok(true),
        "NO" => Ok(false),
        _ => Err(INVALID_FIELDS),
    }
}

fn exclusion(step: &str, error: Error) -> Value
{
    let (code,message) = match error
    {
        Error::Resource(message) => ("E_RESOURCE",message),
        Error::Conflict(message) => ("E_CONFLICT",message),
        Error::Unsupported(message) => ("E_UNSUPPORTED",message),
        Error::Schema(message) => ("E_SCHEMA",message),
        _ => ("E_SCHEMA","ODB++ 패널 구성을 읽을 수 없습니다."),
    };
    json!({"step":step,"code":code,"message":message})
}
