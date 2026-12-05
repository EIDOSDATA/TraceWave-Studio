//! @brief 생성기와 독립적으로 Gerber, XNC 및 Job의 실제 저장 내용을 읽는다.

use super::model::{Aperture, COMMAND_LIMIT, Drill, DrillSet, DrillShape, FILE_LIMIT, Grid, Object, Path, Plot, Segment, Shape, segment_end};
use crate::{Error, Result, canonical_bytes};
use serde_json::Value;
use std::collections::{BTreeMap,BTreeSet};
use std::str::Lines;
use uuid::Uuid;

const GRID_LIMIT: i64 = 1_000_000_000_000;
const MAX_LINE: usize = 65_536;
const INVALID: Error = Error::Schema("등록된 CAM 파일의 명령 또는 수치 문법이 다릅니다.");

/// @brief 지원하는 Gerber 프로파일의 모든 객체, 원래 net과 실제 윤곽을 복원한다.
pub(super) fn gerber(raw: &[u8]) -> Result<Plot>
{
    let mut input = Input::new(raw)?;
    input.field("G04 ","*")?;
    input.exact("%FSLAX66Y66*%")?;
    input.exact("%MOMM*%")?;
    input.exact("%TF.GenerationSoftware,TraceWave,Studio,0.1*%")?;
    let function = input.field("%TF.FileFunction,","*%")?.to_owned();
    let polarity = input.field("%TF.FilePolarity,","*%")?.to_owned();
    let project = identifier(input.field("%TF.SameCoordinates,","*%")?)?;
    let outline = function == "Profile,NP";
    input.exact("%LPD*%")?;
    let size = decimal(input.field("%ADD10C,","*%")?)?;
    if size != if outline {50_000} else {1_000}
    {
        return Err(INVALID);
    }
    input.exact("D10*")?;
    input.exact("G75*")?;
    let mut objects = Vec::new();
    let mut identities = BTreeSet::new();
    let mut tool = 11;
    while input.peek() != Some("M02*")
    {
        let id = identifier(input.field("%TOTraceWaveId,","*%")?)?;
        if !identities.insert(id.clone())
        {
            return Err(Error::Schema("Gerber 원본 객체 식별자가 중복되었습니다."));
        }
        let net = if outline {None} else {Some(decode(input.field("%TO.N,","*%")?)?)};
        let shape = if outline
        {
            Shape::Outline(paths(&mut input,"%TD*%")?)
        }
        else if input.peek() == Some("G36*")
        {
            input.exact("G36*")?;
            let loops = paths(&mut input,"G37*")?;
            input.exact("G37*")?;
            Shape::Region(loops)
        }
        else
        {
            let code = format!("%ADD{tool}");
            let spec = input.field(&code,"*%")?;
            let (form,size) = spec.split_once(',').ok_or(INVALID)?;
            let aperture = match form
            {
                "C" => Aperture::Circle(positive(decimal(size)?)?),
                "R" =>
                {
                    let (w,h) = size.split_once('X').ok_or(INVALID)?;
                    Aperture::Rectangle([positive(decimal(w)?)?,positive(decimal(h)?)?])
                }
                _ => return Err(INVALID),
            };
            input.exact(&format!("D{tool}*"))?;
            tool += 1;
            if input.peek() == Some("G01*")
            {
                let Aperture::Circle(width) = aperture else
                {
                    return Err(INVALID);
                };
                let start = path_start(&mut input)?;
                let segment = draw(&mut input,false)?;
                check_segment(start,&segment)?;
                Shape::Stroke {width,path:Path {start,segments:vec![segment]}}
            }
            else
            {
                let center = gerber_xy(input.field("","D03*")?)?;
                Shape::Flash {center,aperture}
            }
        };
        input.exact("%TD*%")?;
        objects.push(Object {id,net,shape});
    }
    input.exact("M02*")?;
    input.end()?;
    Ok(Plot {function,polarity,project,objects})
}

/// @brief 각 Gerber 좌표에 연결된 선과 원호를 끝까지 읽고 닫힌 경계를 검사한다.
fn paths(input: &mut Input<'_>, terminator: &str) -> Result<Vec<Path>>
{
    let mut paths = Vec::new();
    while input.peek() != Some(terminator)
    {
        let start = path_start(input)?;
        let mut cursor = start;
        let mut segments = Vec::new();
        while input.peek() != Some(terminator) && !input.is_move()
        {
            let segment = draw(input,true)?;
            check_segment(cursor,&segment)?;
            cursor = segment_end(&segment);
            segments.push(segment);
        }
        if segments.is_empty() || cursor != start
        {
            return Err(Error::Geometry("Gerber의 실제 저장된 제조 윤곽이 닫히지 않았습니다."));
        }
        paths.push(Path {start,segments});
    }
    if paths.is_empty()
    {
        return Err(INVALID);
    }
    Ok(paths)
}

fn path_start(input: &mut Input<'_>) -> Result<Grid>
{
    input.exact("G01*")?;
    gerber_xy(input.field("","D02*")?)
}

fn draw(input: &mut Input<'_>, explicit_line: bool) -> Result<Segment>
{
    let arc = match input.peek()
    {
        Some("G02*") => Some(false),
        Some("G03*") => Some(true),
        _ => None,
    };
    if let Some(counterclockwise) = arc
    {
        input.next()?;
        let words = input.field("","D01*")?;
        let (xy,offsets) = words.split_once('I').ok_or(INVALID)?;
        let (i,j) = offsets.split_once('J').ok_or(INVALID)?;
        return Ok(Segment::Arc {end:gerber_xy(xy)?,offset:[integer(i)?,integer(j)?],counterclockwise});
    }
    if explicit_line
    {
        input.exact("G01*")?;
    }
    Ok(Segment::Line(gerber_xy(input.field("","D01*")?)?))
}

/// @brief 실제 저장 좌표가 퇴화하지 않고 원호 양끝이 같은 원에 있는지 확인한다.
fn check_segment(from: Grid, segment: &Segment) -> Result<()>
{
    match *segment
    {
        Segment::Line(end) if from == end => Err(Error::Geometry("Gerber 파일에 길이 없는 직선이 있습니다.")),
        Segment::Arc {end,offset,..} =>
        {
            let center = [from[0]+offset[0],from[1]+offset[1]];
            let first = (offset[0] as f64).hypot(offset[1] as f64);
            let last = ((end[0]-center[0]) as f64).hypot((end[1]-center[1]) as f64);
            if first <= 0.0 || (last-first).abs() > 3.0 || center.iter().any(|coord| coord.unsigned_abs() >= GRID_LIMIT as u64)
            {
                return Err(Error::Geometry("Gerber에 실제 끝점과 반지름이 일치하지 않는 원호가 있습니다."));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// @brief 별도의 XNC 문법으로 도금 그룹과 완성 치수, 원형 홀 및 슬롯을 복원한다.
pub(super) fn xnc(raw: &[u8]) -> Result<DrillSet>
{
    let mut input = Input::new(raw)?;
    input.exact("M48")?;
    let function = input.field("; #@! TF.FileFunction,","")?.to_owned();
    input.exact("; #@! TF.GenerationSoftware,TraceWave,Studio,0.1")?;
    input.exact("METRIC")?;
    let mut tools = BTreeMap::new();
    while input.peek() != Some("%")
    {
        let (tool,width) = input.field("T","")?.split_once('C').ok_or(INVALID)?;
        let tool = tool_id(tool)?;
        if tools.insert(tool,positive(decimal(width)?)?).is_some()
        {
            return Err(Error::Schema("XNC 완성 치수 그룹 ID가 중복되었습니다."));
        }
    }
    input.exact("%")?;
    let mut objects = Vec::new();
    let mut used = BTreeSet::new();
    let mut ids = BTreeSet::new();
    while input.peek() != Some("M30")
    {
        let id = identifier(input.field("; #@! TOTraceWaveId,","")?)?;
        if !ids.insert(id.clone())
        {
            return Err(Error::Schema("XNC 원본 홀 식별자가 중복되었습니다."));
        }
        let tool = tool_id(input.field("T","")?)?;
        let width = *tools.get(&tool).ok_or(INVALID)?;
        used.insert(tool);
        let shape = if input.peek() == Some("G05")
        {
            input.exact("G05")?;
            DrillShape::Circle(xnc_xy(input.next()?)?)
        }
        else
        {
            let start = xnc_xy(input.field("G00","")?)?;
            input.exact("M15")?;
            let end = xnc_xy(input.field("G01","")?)?;
            input.exact("M16")?;
            if start == end
            {
                return Err(Error::Geometry("XNC에 길이 없는 실제 슬롯이 있습니다."));
            }
            DrillShape::Slot {start,end}
        };
        objects.push(Drill {id,width,shape});
    }
    input.exact("M30")?;
    input.end()?;
    if objects.is_empty() || used.len() != tools.len()
    {
        return Err(Error::Integrity("XNC 실제 홀과 완성 치수 표의 대응이 다릅니다."));
    }
    Ok(DrillSet {function,objects})
}

/// @brief Job 원문의 정규 JSON과 상대 파일명, 실제 파일의 층/도금 속성을 대조한다.
pub(super) fn job(raw: &[u8], expected: &Value, functions: &BTreeMap<String,(String,String)>) -> Result<()>
{
    if raw.is_empty() || raw.len() > FILE_LIMIT
    {
        return Err(Error::Resource("Gerber Job 바이트가 상한을 벗어났습니다."));
    }
    let parsed: Value = serde_json::from_slice(raw)?;
    if canonical_bytes(&parsed)? != raw || &parsed != expected
    {
        return Err(Error::Integrity("Gerber Job의 실제 속성과 고정 원본이 다릅니다."));
    }
    let entries = parsed["FilesAttributes"].as_array().filter(|rows| (1..=39).contains(&rows.len()) && rows.len() == functions.len())
        .ok_or(Error::Integrity("Gerber Job의 실제 파일 수가 고정 원본과 다릅니다."))?;
    let mut names = BTreeSet::new();
    for entry in entries
    {
        let name = entry["Path"].as_str().filter(|name| !name.is_empty() && name.len() <= 120
            && name.bytes().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch,b'-' | b'.')))
            .ok_or(Error::Schema("Gerber Job의 파일 참조는 단일 상대 이름이어야 합니다."))?;
        let (function,polarity) = functions.get(name).ok_or(Error::Integrity("Gerber Job에서 등록하지 않은 실제 파일을 참조합니다."))?;
        if !names.insert(name) || entry["FileFunction"] != function.as_str() || entry["FilePolarity"] != polarity.as_str()
        {
            return Err(Error::Integrity("Gerber Job과 실제 Gerber/XNC에서 파일 역할 또는 이미지 극성이 다릅니다."));
        }
    }
    Ok(())
}

struct Input<'a>
{
    lines: std::iter::Peekable<Lines<'a>>,
}

impl<'a> Input<'a>
{
    fn new(raw: &'a [u8]) -> Result<Self>
    {
        if raw.is_empty() || raw.len() > FILE_LIMIT
        {
            return Err(Error::Resource("CAM 입력 파일의 바이트가 상한을 벗어났습니다."));
        }
        if !raw.is_ascii()
        {
            return Err(Error::Schema("CAM 그래픽 또는 드릴 파일의 ASCII 문법이 다릅니다."));
        }
        let source = std::str::from_utf8(raw).map_err(|_| INVALID)?;
        let mut count = 0;
        for line in source.lines()
        {
            count += 1;
            if count > COMMAND_LIMIT || line.len() > MAX_LINE
            {
                return Err(Error::Resource("CAM 명령의 길이 또는 전체 명령 수가 상한을 초과했습니다."));
            }
        }
        Ok(Self {lines:source.lines().peekable()})
    }

    fn next(&mut self) -> Result<&'a str>
    {
        self.lines.next().ok_or(INVALID)
    }

    fn peek(&mut self) -> Option<&'a str>
    {
        self.lines.peek().copied()
    }

    fn is_move(&self) -> bool
    {
        let mut lookahead = self.lines.clone();
        lookahead.next() == Some("G01*") && lookahead.next().is_some_and(|line| line.ends_with("D02*"))
    }

    fn exact(&mut self, expected: &str) -> Result<()>
    {
        if self.next()? != expected
        {
            return Err(INVALID);
        }
        Ok(())
    }

    fn field(&mut self, start: &str, end: &str) -> Result<&'a str>
    {
        self.next()?.strip_prefix(start).and_then(|line| line.strip_suffix(end)).ok_or(INVALID)
    }

    fn end(&mut self) -> Result<()>
    {
        if self.peek().is_some()
        {
            return Err(Error::Schema("CAM 종료 명령 뒤에 별도 입력이 있습니다."));
        }
        Ok(())
    }
}

fn gerber_xy(words: &str) -> Result<Grid>
{
    let (x,y) = words.strip_prefix('X').and_then(|value| value.split_once('Y')).ok_or(INVALID)?;
    Ok([integer(x)?,integer(y)?])
}

fn xnc_xy(words: &str) -> Result<Grid>
{
    let (x,y) = words.strip_prefix('X').and_then(|value| value.split_once('Y')).ok_or(INVALID)?;
    Ok([decimal(x)?,decimal(y)?])
}

fn integer(value: &str) -> Result<i64>
{
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || digits.len() > 12 || !digits.bytes().all(|ch| ch.is_ascii_digit())
    {
        return Err(INVALID);
    }
    let number = value.parse::<i64>().map_err(|_| INVALID)?;
    if number.unsigned_abs() >= GRID_LIMIT as u64
    {
        return Err(Error::Resource("CAM 6.6 좌표가 유한 범위를 벗어났습니다."));
    }
    Ok(number)
}

fn decimal(value: &str) -> Result<i64>
{
    let (whole,fraction) = value.split_once('.').ok_or(INVALID)?;
    if fraction.is_empty() || fraction.len() > 6 || !fraction.bytes().all(|ch| ch.is_ascii_digit())
    {
        return Err(INVALID);
    }
    let whole = integer(whole)?;
    let fraction_number = fraction.parse::<i64>().map_err(|_| INVALID)?*10i64.pow((6-fraction.len()) as u32);
    let sign = if value.starts_with('-') {-1} else {1};
    let number = whole.checked_mul(1_000_000).and_then(|mm| mm.checked_add(sign*fraction_number)).ok_or(INVALID)?;
    if number.unsigned_abs() >= GRID_LIMIT as u64
    {
        return Err(Error::Resource("CAM 소수 mm가 유한 범위를 벗어났습니다."));
    }
    Ok(number)
}

fn positive(value: i64) -> Result<i64>
{
    if value <= 0
    {
        return Err(Error::Geometry("CAM 조리개 폭과 XNC 완성 지름은 양수여야 합니다."));
    }
    Ok(value)
}

fn tool_id(value: &str) -> Result<i64>
{
    if value.len() != 2
    {
        return Err(INVALID);
    }
    positive(integer(value)?)
}

fn identifier(value: &str) -> Result<String>
{
    let id = Uuid::parse_str(value).map_err(|_| INVALID)?;
    if id.to_string() != value
    {
        return Err(INVALID);
    }
    Ok(value.to_owned())
}

fn decode(value: &str) -> Result<String>
{
    if value.chars().any(|ch| !ch.is_ascii() || ch.is_control() || matches!(ch,',' | '%' | '*'))
    {
        return Err(INVALID);
    }
    decode_escapes(value).map_err(|error| match error {
        Error::Resource(_) => error,
        _ => INVALID,
    })
}

/// @brief CAM 속성이 지정한 사전 정의 Unicode escape를 실제 코드 포인트로 읽는다.
pub(super) fn decode_escapes(value: &str) -> Result<String>
{
    let mut input = value.chars();
    let mut output = String::new();
    while let Some(ch) = input.next()
    {
        if ch == '\\'
        {
            let length = match input.next()
            {
                Some('u') => 4,
                Some('U') => 8,
                _ => return Err(Error::Unsupported("지원하지 않는 CAM 속성 escape입니다.")),
            };
            let hex = input.by_ref().take(length).collect::<String>();
            if hex.len() != length || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(Error::Unsupported("지원하지 않는 CAM 속성 escape입니다."));
            }
            let code = u32::from_str_radix(&hex,16).map_err(|_| Error::Unsupported("지원하지 않는 CAM 속성 escape입니다."))?;
            output.push(char::from_u32(code).ok_or(Error::Schema("CAM 속성의 Unicode 코드 포인트가 유효하지 않습니다."))?);
        }
        else
        {
            output.push(ch);
        }
        if output.len() > MAX_LINE
        {
            return Err(Error::Resource("CAM에서 읽은 속성 문자열이 상한을 초과했습니다."));
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use super::super::writer;

    /// @brief 원래 속성의 문자와 XNC 슬롯 방향을 보존하고 바뀐 원호 반지름을 검출한다.
    #[test]
    fn cam_reader_checks_stored_geometry_and_escaped_attributes()
    {
        let identity = Uuid::from_u128(2).to_string();
        let plot = Plot {function:"Copper,L1,Top".to_owned(),polarity:"Positive".to_owned(),
            project:Uuid::from_u128(1).to_string(),objects:vec![Object {id:identity.clone(),net:Some("부품 %,\\ 𝄞".to_owned()),
                shape:Shape::Stroke {width:150_000,path:Path {start:[1_000_000,0],
                    segments:vec![Segment::Arc {end:[0,1_000_000],offset:[-1_000_000,0],counterclockwise:true}]}}}]};
        let expected = writer::gerber(&plot).unwrap();
        assert_eq!(gerber(&expected).unwrap(),plot);
        let damaged = String::from_utf8(expected).unwrap().replace("I-1000000J0D01","I-1000123J0D01");
        assert!(matches!(gerber(damaged.as_bytes()),Err(Error::Geometry(_))));
        let drill = DrillSet {function:"Plated,1,2,PTH".to_owned(),objects:vec![Drill {id:identity,width:300_000,
            shape:DrillShape::Slot {start:[-1_250_000,1_250],end:[-750_000,20_000]}}]};
        assert_eq!(xnc(&writer::xnc(&drill).unwrap()).unwrap(),drill);
    }
}
