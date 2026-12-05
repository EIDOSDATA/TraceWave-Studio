//! @brief 공개 XNC 원문의 단위, 절대 드릴 위치와 실제 직선 슬롯을 읽는다.

use super::{Attributes, MAX_OPERATIONS, decimal, source_id_loss};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Point = [f64;2];

#[derive(Clone,Copy)]
enum Unit
{
    Millimeter,
    Inch,
}

impl Unit
{
    fn scale(self) -> f64
    {
        match self
        {
            Self::Millimeter => 1.0,
            Self::Inch => 25.4,
        }
    }

    fn label(self) -> &'static str
    {
        match self
        {
            Self::Millimeter => "mm",
            Self::Inch => "inch",
        }
    }
}

#[derive(Clone,Copy,Eq,PartialEq)]
enum Mode
{
    Drill,
    Rout,
}

struct Reader
{
    attributes: Attributes,
    tools: BTreeMap<u8,f64>,
    holes: Vec<Value>,
    report_bytes: usize,
    report_limit: usize,
    unit: Option<Unit>,
    selected_diameter_mm: Option<f64>,
    mode: Option<Mode>,
    down: bool,
    current: Option<Point>,
    header: bool,
    ended: bool,
}

/// @brief 헤더 이후의 명시 단위와 공구 상태에서만 완성 홀과 슬롯을 해석한다.
pub(super) fn read(source: &str, report_limit: usize) -> Result<Value>
{
    let mut lines = source.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some("M48")
    {
        return Err(Error::Schema("XNC M48 header가 없습니다."));
    }
    let mut reader = Reader {
        attributes:Attributes::default(),tools:BTreeMap::new(),holes:Vec::new(),
        report_bytes:0,report_limit,unit:None,selected_diameter_mm:None,
        mode:None,down:false,current:None,header:true,ended:false,
    };
    for line in lines
    {
        reader.line(line)?;
    }
    reader.finish()
}

impl Reader
{
    fn line(&mut self, line: &str) -> Result<()>
    {
        if self.ended
        {
            return Err(Error::Schema("XNC M30 뒤 데이터가 있습니다."));
        }
        if line.starts_with(';')
        {
            if let Some(attribute) = line.strip_prefix("; #@! ")
            {
                self.attributes.command(attribute.trim())?;
            }
            return Ok(());
        }
        if self.header
        {
            return self.header_line(line);
        }
        self.body_line(line)
    }

    fn header_line(&mut self, line: &str) -> Result<()>
    {
        let unit = match line
        {
            "METRIC" | "METRIC,TZ" | "METRIC,LZ" => Unit::Millimeter,
            "INCH" | "INCH,TZ" | "INCH,LZ" => Unit::Inch,
            "%" =>
            {
                self.header = false;
                return Ok(());
            }
            "FMAT,2" => return Ok(()),
            _ => return self.define_tool(line),
        };
        if self.unit.is_some()
        {
            return Err(Error::Unsupported("XNC 단위가 중복 선언됐습니다."));
        }
        self.unit = Some(unit);
        Ok(())
    }

    fn define_tool(&mut self, line: &str) -> Result<()>
    {
        let (id,diameter) = line.strip_prefix('T').and_then(|value| value.split_once('C'))
            .and_then(|(id,diameter)| tool_number(id).map(|id| (id,diameter)))
            .ok_or(Error::Unsupported("지원하지 않는 XNC 헤더입니다."))?;
        let unit = self.unit.ok_or(Error::Unsupported("XNC 공구 선언 전에 단위를 지정해야 합니다."))?;
        let width = decimal(diameter)?*unit.scale();
        if id == 0 || self.tools.contains_key(&id) || width <= 0.0
        {
            return Err(Error::Schema("XNC 공구의 선언 또는 완성 치수가 유효하지 않습니다."));
        }
        self.tools.insert(id,width);
        Ok(())
    }

    fn body_line(&mut self, line: &str) -> Result<()>
    {
        let unit = self.unit.ok_or(Error::Schema("XNC 원문에서 단위를 추정할 수 없습니다."))?;
        match line
        {
            "G90" => Ok(()),
            "M71" if matches!(unit,Unit::Millimeter) => Ok(()),
            "M72" if matches!(unit,Unit::Inch) => Ok(()),
            "M71" | "M72" => Err(Error::Schema("XNC 본문 단위가 헤더와 다릅니다.")),
            "M30" if self.down => Err(Error::Schema("XNC 공구가 내려간 상태에서 종료했습니다.")),
            "M30" =>
            {
                self.ended = true;
                Ok(())
            }
            "G05" if self.down => Err(Error::Schema("라우팅 중 드릴 모드로 바꿀 수 없습니다.")),
            "G05" =>
            {
                self.mode = Some(Mode::Drill);
                Ok(())
            }
            "M15" | "M16" => self.tool_motion(line == "M15"),
            _ =>
            {
                if let Some(id) = line.strip_prefix('T').and_then(tool_number)
                {
                    return self.select_tool(id);
                }
                if let Some((start,end)) = line.split_once("G85")
                {
                    return self.cycle_slot(start,end,unit);
                }
                self.move_to(line,unit)
            }
        }
    }

    fn tool_motion(&mut self, lower: bool) -> Result<()>
    {
        if self.mode != Some(Mode::Rout) || self.current.is_none() || self.down == lower
        {
            return Err(Error::Schema("XNC 라우팅 공구의 상하 상태가 유효하지 않습니다."));
        }
        self.down = lower;
        Ok(())
    }

    fn select_tool(&mut self, id: u8) -> Result<()>
    {
        if self.down
        {
            return Err(Error::Schema("라우팅 중 다른 XNC 공구를 선택할 수 없습니다."));
        }
        let diameter = self.tools.get(&id).ok_or(Error::Schema("헤더에 선언한 XNC 공구를 선택하십시오."))?;
        self.selected_diameter_mm = Some(*diameter);
        Ok(())
    }

    fn cycle_slot(&mut self, start: &str, end: &str, unit: Unit) -> Result<()>
    {
        let error = || Error::Unsupported("XNC G85 슬롯에는 명시 소수 절대좌표와 선택한 공구가 필요합니다.");
        let width = self.selected_diameter_mm.filter(|_| !self.down && self.mode != Some(Mode::Rout)).ok_or_else(error)?;
        let (x,y) = xy_words(start).filter(|(x,y)| explicit_decimal(x) && explicit_decimal(y)).ok_or_else(error)?;
        let start = coordinates((x,y),unit)?;
        let (x,y) = endpoint_words(end).ok_or_else(error)?;
        let endpoint = |word: Option<&str>, original| match word
        {
            Some(value) if explicit_decimal(value) => coordinate(value,unit),
            Some(_) => Err(error()),
            None => Ok(original),
        };
        let target = [endpoint(x,start[0])?,endpoint(y,start[1])?];
        self.slot(start,target,width)?;
        self.current = Some(target);
        self.mode = Some(Mode::Drill);
        Ok(())
    }

    fn move_to(&mut self, line: &str, unit: Unit) -> Result<()>
    {
        let error = || Error::Unsupported("XNC는 명시 소수 좌표의 드릴과 직선 라우팅만 지원합니다.");
        let (command,body) = if let Some(body) = line.strip_prefix("G00")
        {
            ("rapid",body)
        }
        else if let Some(body) = line.strip_prefix("G01")
        {
            ("route",body)
        }
        else
        {
            ("drill",line)
        };
        let width = self.selected_diameter_mm.ok_or_else(error)?;
        let words = xy_words(body).filter(|(x,y)| decimal_word(x) && decimal_word(y)).ok_or_else(error)?;
        let target = coordinates(words,unit)?;
        match command
        {
            "rapid" if !self.down => self.mode = Some(Mode::Rout),
            "rapid" => return Err(Error::Schema("XNC 공구가 내려간 채 급속 이동했습니다.")),
            "route" =>
            {
                let start = self.current.filter(|start| *start != target && self.down && self.mode == Some(Mode::Rout))
                    .ok_or(Error::Schema("XNC 직선 라우팅의 상태 또는 끝점이 유효하지 않습니다."))?;
                self.slot(start,target,width)?;
            }
            "drill" if self.mode == Some(Mode::Drill) =>
            {
                self.push(json!({"kind":"circle","center_mm":target,"finished_diameter_mm":width,
                    "tool_diameter_mm":null,"attributes":self.attributes.object}))?;
            }
            _ => return Err(Error::Schema("XNC drill 모드 없이 홀 좌표가 나타났습니다.")),
        }
        self.current = Some(target);
        Ok(())
    }

    fn slot(&mut self, start: Point, end: Point, width: f64) -> Result<()>
    {
        if start == end
        {
            return Err(Error::Geometry("XNC 슬롯의 시작과 끝이 같을 수 없습니다."));
        }
        self.push(json!({"kind":"slot","start_mm":start,"end_mm":end,"finished_width_mm":width,
            "tool_diameter_mm":null,"attributes":self.attributes.object}))
    }

    fn push(&mut self, hole: Value) -> Result<()>
    {
        let bytes = canonical_bytes(&hole)?.len();
        self.report_bytes += bytes;
        if self.report_bytes > self.report_limit || self.holes.len() >= MAX_OPERATIONS
        {
            return Err(Error::Resource("XNC 완성 홀 수 또는 읽기 보고서의 바이트 상한을 초과했습니다."));
        }
        self.holes.push(hole);
        Ok(())
    }

    fn finish(self) -> Result<Value>
    {
        if !self.ended
        {
            return Err(Error::Schema("XNC M30 종료가 누락됐습니다."));
        }
        let unit = self.unit.ok_or(Error::Schema("XNC 단위 선언이 필요합니다."))?;
        let plating = match self.attributes.file.get(".FileFunction").and_then(|row| row.first()).map(String::as_str)
        {
            Some("Plated") => "plated",
            Some("NonPlated") => "unplated",
            _ => "unknown",
        };
        let mut losses: Vec<_> = source_id_loss(&self.holes).into_iter().collect();
        if !self.holes.is_empty() && plating == "unknown"
        {
            losses.push(json!({"code":"xnc_plating_unspecified","message":"NC 원문에 도금 분류가 없어 미정으로 유지합니다.",
                "affected_objects":self.holes.len(),"raw_preserved":true}));
        }
        Ok(json!({"schema":"rfad.xnc-read/0.1","unit":unit.label(),"file_attributes":self.attributes.file,
            "plating":plating,"holes":self.holes,"losses":losses}))
    }
}

fn xy_words(value: &str) -> Option<(&str,&str)>
{
    value.strip_prefix('X')?.split_once('Y')
}

fn endpoint_words(value: &str) -> Option<(Option<&str>,Option<&str>)>
{
    if let Some(x) = value.strip_prefix('X')
    {
        if let Some((x,y)) = x.split_once('Y')
        {
            return Some((Some(x),Some(y)));
        }
        return Some((Some(x),None));
    }
    value.strip_prefix('Y').map(|y| (None,Some(y)))
}

fn explicit_decimal(value: &str) -> bool
{
    value.contains('.') && decimal_word(value)
}

fn decimal_word(value: &str) -> bool
{
    let raw = value.strip_prefix(['+','-']).unwrap_or(value);
    let (whole,fraction) = raw.split_once('.').unwrap_or((raw,""));
    !whole.is_empty() && whole.bytes().all(|c| c.is_ascii_digit()) && fraction.bytes().all(|c| c.is_ascii_digit())
}

fn coordinate(value: &str, unit: Unit) -> Result<f64>
{
    Ok(decimal(value)?*unit.scale())
}

fn coordinates((x,y): (&str,&str), unit: Unit) -> Result<Point>
{
    Ok([coordinate(x,unit)?,coordinate(y,unit)?])
}

fn tool_number(value: &str) -> Option<u8>
{
    if !(1..=2).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse().ok()
}
