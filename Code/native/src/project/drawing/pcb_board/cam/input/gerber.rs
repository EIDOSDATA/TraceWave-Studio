//! @brief 단일 Gerber X2 원문의 절대좌표, 형상, 이미지와 객체 속성을 읽는다.

use super::{Attributes, FILE_LIMIT, MAX_OPERATIONS, Tags, Unit, attribute_loss, decimal, source_id_loss};
use crate::{Error, Result, canonical_bytes};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Point = [f64;2];
const COORDINATE_ERROR: Error = Error::Schema("Gerber 좌표 명령 또는 단위 선언이 유효하지 않습니다.");
const REPORT_LIMIT: Error = Error::Resource("Gerber 읽기 보고서 또는 기하 개수의 상한을 초과했습니다.");

#[derive(Clone,Copy)]
enum Interpolation
{
    Line,
    Clockwise,
    Counterclockwise,
}

#[derive(Clone,Copy)]
enum Operation
{
    Draw,
    Move,
    Flash,
}

#[derive(Serialize)]
struct Aperture
{
    kind: char,
    size_mm: Vec<f64>,
    attributes: Tags,
}

struct Format
{
    trailing: bool,
    axes: [[u32;2];2],
}

impl Format
{
    /// @brief 명시한 생략 방향과 X/Y 자리수를 각각 유지한다.
    fn read(command: &str) -> Result<Self>
    {
        let [b'F',b'S',mode @ (b'L' | b'T'),b'A',b'X',ix,fx,b'Y',iy,fy] = command.as_bytes() else
        {
            return Err(Error::Unsupported("Gerber는 절대 좌표와 축별 1~6자리 형식만 지원합니다."));
        };
        let digits = [ix,fx,iy,fy];
        if !digits.iter().all(|digit| (b'1'..=b'6').contains(digit))
        {
            return Err(Error::Unsupported("Gerber는 절대 좌표와 축별 1~6자리 형식만 지원합니다."));
        }
        let [ix,fx,iy,fy] = digits.map(|digit| u32::from(*digit-b'0'));
        Ok(Self {trailing:*mode == b'T',axes:[[ix,fx],[iy,fy]]})
    }

    fn coordinate(&self, word: Option<&str>, axis: usize, unit: Unit) -> Result<Option<f64>>
    {
        let Some(word) = word else
        {
            return Ok(None);
        };
        let [integer,fraction] = self.axes[axis];
        let unsigned = word.strip_prefix(['+','-']).unwrap_or(word);
        let len = unsigned.len() as u32;
        if len > integer+fraction
        {
            return Err(Error::Resource("Gerber 좌표가 선언한 자리수를 초과했습니다."));
        }
        let mut coordinate: i64 = word.parse().map_err(|_| COORDINATE_ERROR)?;
        if self.trailing
        {
            coordinate *= 10_i64.pow(integer+fraction-len);
        }
        Ok(Some(coordinate as f64*10_f64.powi(-(fraction as i32))*unit.scale()))
    }

    fn report(&self) -> [String;5]
    {
        let mode = if self.trailing {"T"} else {"L"};
        [mode.to_owned(),self.axes[0][0].to_string(),self.axes[0][1].to_string(),
            self.axes[1][0].to_string(),self.axes[1][1].to_string()]
    }
}

#[derive(Default)]
struct Region
{
    loops: Vec<Vec<Value>>,
    contour: Vec<Value>,
    start: Option<Point>,
    end: Option<Point>,
    bytes: usize,
    edges: usize,
}

impl Region
{
    /// @brief 원문의 contour를 자동 변경 없이 닫고 다음 contour 시작점을 분리한다.
    fn finish_contour(&mut self) -> Result<()>
    {
        if let (Some(start),Some(end)) = (self.start.take(),self.end.take())
        {
            if distance(start,end) > 3e-6
            {
                return Err(Error::Geometry("Gerber region의 contour가 닫히지 않았습니다."));
            }
            self.loops.push(std::mem::take(&mut self.contour));
        }
        Ok(())
    }

    fn push_edge(&mut self, start: Point, end: Point, edge: Value, budget: usize) -> Result<()>
    {
        self.start.get_or_insert(start);
        self.end = Some(end);
        self.bytes += canonical_bytes(&edge)?.len();
        self.edges += 1;
        if self.bytes > budget || self.edges > MAX_OPERATIONS
        {
            return Err(REPORT_LIMIT);
        }
        self.contour.push(edge);
        Ok(())
    }
}

#[derive(Default)]
struct Reader
{
    attributes: Attributes,
    apertures: BTreeMap<u32,Aperture>,
    aperture_bytes: usize,
    objects: Vec<Value>,
    format: Option<Format>,
    unit: Option<Unit>,
    current: Option<Point>,
    selected: Option<u32>,
    interpolation: Option<Interpolation>,
    modal: Option<Operation>,
    region: Option<Region>,
    clear: bool,
    quadrant: bool,
    ended: bool,
    report_limit: usize,
    report_bytes: usize,
    commands: usize,
}

/// @brief 일반 명령과 주기적 확장 블록을 원문 순서에 따라 처리한다.
pub(super) fn read(source: &str, report_limit: usize) -> Result<Value>
{
    let mut reader = Reader {report_limit,..Reader::default()};
    let mut remaining = source.trim_start();
    while !remaining.is_empty()
    {
        if let Some(extended) = remaining.strip_prefix('%')
        {
            let (commands,rest) = extended.split_once('%').ok_or(Error::Schema("Gerber 확장 명령이 닫히지 않았습니다."))?;
            for command in commands.split('*').map(str::trim).filter(|command| !command.is_empty())
            {
                reader.command(true,command)?;
            }
            remaining = rest.trim_start();
        }
        else
        {
            let (command,rest) = remaining.split_once('*').ok_or(Error::Schema("Gerber 일반 명령이 닫히지 않았습니다."))?;
            reader.command(false,command.trim())?;
            remaining = rest.trim_start();
        }
    }
    reader.finish()
}

impl Reader
{
    fn command(&mut self, extended: bool, body: &str) -> Result<()>
    {
        self.commands += 1;
        if self.commands > MAX_OPERATIONS*4
        {
            return Err(Error::Resource("Gerber 명령 수 상한을 초과했습니다."));
        }
        if self.ended
        {
            return Err(Error::Schema("Gerber M02 종료 뒤 명령이 있습니다."));
        }
        if body.starts_with("G04")
        {
            return Ok(());
        }
        if extended
        {
            return self.extension(body);
        }
        match body
        {
            "G1" | "G01" =>
            {
                self.interpolation = Some(Interpolation::Line);
                Ok(())
            }
            "G2" | "G02" =>
            {
                self.interpolation = Some(Interpolation::Clockwise);
                Ok(())
            }
            "G3" | "G03" =>
            {
                self.interpolation = Some(Interpolation::Counterclockwise);
                Ok(())
            }
            "G75" =>
            {
                self.quadrant = true;
                Ok(())
            }
            "G36" if self.region.is_some() => Err(Error::Schema("Gerber region이 중첩되어 있습니다.")),
            "G36" =>
            {
                self.region = Some(Region::default());
                Ok(())
            }
            "G37" => self.finish_region(),
            "M02" if self.region.is_some() => Err(Error::Schema("Gerber region이 열린 상태에서 종료했습니다.")),
            "M02" =>
            {
                self.ended = true;
                Ok(())
            }
            _ =>
            {
                if let Some(number) = body.strip_prefix('D').and_then(aperture_number).filter(|number| *number >= 10)
                {
                    if !self.apertures.contains_key(&number)
                    {
                        return Err(Error::Schema("선택한 Gerber 개구가 선언되지 않았습니다."));
                    }
                    self.selected = Some(number);
                    return Ok(());
                }
                self.geometry_command(body)
            }
        }
    }

    fn extension(&mut self, body: &str) -> Result<()>
    {
        match body
        {
            "MOMM" | "MOIN" =>
            {
                if self.unit.is_some()
                {
                    return Err(Error::Unsupported("Gerber 단위를 두 번 선언하거나 바꿀 수 없습니다."));
                }
                self.unit = Some(if body == "MOMM" {Unit::Millimeter} else {Unit::Inch});
                Ok(())
            }
            "LPD" | "LPC" =>
            {
                if self.region.is_some()
                {
                    return Err(Error::Unsupported("Gerber region 진행 중 객체 극성을 바꿀 수 없습니다."));
                }
                self.clear = body == "LPC";
                Ok(())
            }
            "LMN" | "LR0" | "LS1" => Ok(()),
            _ if body.get(..2).is_some_and(|tag| matches!(tag,"TF" | "TO" | "TA" | "TD")) =>
                self.attributes.command(body),
            _ if body.starts_with("FS") =>
            {
                if self.format.is_some()
                {
                    return Err(Error::Unsupported("Gerber 절대좌표 형식은 한 번만 선언해야 합니다."));
                }
                self.format = Some(Format::read(body)?);
                Ok(())
            }
            _ if body.starts_with("ADD") => self.define_aperture(body),
            _ => Err(Error::Unsupported("지원하지 않는 Gerber 확장 명령입니다.")),
        }
    }

    fn define_aperture(&mut self, body: &str) -> Result<()>
    {
        let error = || Error::Unsupported("Gerber에는 명시 단위와 원형·사각·타원 표준 개구만 지원합니다.");
        let (definition,dimensions) = body.strip_prefix("ADD").and_then(|body| body.split_once(',')).ok_or_else(error)?;
        let (number,kind) = definition.split_at_checked(definition.len().saturating_sub(1)).ok_or_else(error)?;
        let number = aperture_number(number).ok_or_else(error)?;
        let kind = match kind
        {
            "C" => 'C',
            "R" => 'R',
            "O" => 'O',
            _ => return Err(error()),
        };
        let scale = self.unit.ok_or_else(error)?.scale();
        let expected = if kind == 'C' {1} else {2};
        let values: Vec<_> = dimensions.splitn(expected+1,'X').collect();
        if number < 10 || self.apertures.contains_key(&number) || values.len() != expected
        {
            return Err(Error::Schema("Gerber 개구 번호 또는 치수 수가 다릅니다."));
        }
        let size_mm = values.iter().map(|value| Ok(decimal(value)?*scale)).collect::<Result<Vec<_>>>()?;
        if size_mm.iter().any(|width| *width < 0.0 || *width == 0.0 && kind != 'C')
        {
            return Err(Error::Schema("Gerber의 실제 표준 개구 치수가 유효하지 않습니다."));
        }
        self.aperture_bytes += canonical_bytes(&json!(self.attributes.aperture))?.len();
        if self.aperture_bytes > FILE_LIMIT || self.apertures.len() >= MAX_OPERATIONS
        {
            return Err(Error::Resource("Gerber 표준 개구와 반복 속성의 보존 상한을 초과했습니다."));
        }
        self.apertures.insert(number,Aperture {kind,size_mm,attributes:self.attributes.aperture.clone()});
        Ok(())
    }

    fn geometry_command(&mut self, body: &str) -> Result<()>
    {
        let body = self.inline_interpolation(body);
        let fields = coordinate_words(body)?;
        let format = self.format.as_ref().ok_or(COORDINATE_ERROR)?;
        let unit = self.unit.ok_or(COORDINATE_ERROR)?;
        let operation = match fields[4]
        {
            Some(word) => match word.parse::<u32>()
            {
                Ok(1) => Operation::Draw,
                Ok(2) => Operation::Move,
                Ok(3) => Operation::Flash,
                _ => return Err(Error::Schema("Gerber D 동작 번호가 유효하지 않습니다.")),
            },
            None => self.modal.ok_or(Error::Schema("Gerber D 동작이 명시되지 않았습니다."))?,
        };
        self.modal = Some(operation);
        let target = [format.coordinate(fields[0],0,unit)?,format.coordinate(fields[1],1,unit)?];
        let target = match (target,self.current)
        {
            ([Some(x),Some(y)],_) => [x,y],
            ([x,y],Some([current_x,current_y])) => [x.unwrap_or(current_x),y.unwrap_or(current_y)],
            _ => return Err(Error::Schema("처음 Gerber 이동이나 flash의 X/Y 좌표를 모두 지정해야 합니다.")),
        };
        match operation
        {
            Operation::Move =>
            {
                if let Some(region) = self.region.as_mut()
                {
                    region.finish_contour()?;
                }
            }
            Operation::Flash => self.flash(target)?,
            Operation::Draw =>
            {
                let start = self.current.ok_or(Error::Schema("Gerber 그리기의 시작점이 지정되지 않았습니다."))?;
                self.draw(start,target,&fields[2..4])?;
            }
        }
        self.current = Some(target);
        Ok(())
    }

    fn inline_interpolation<'a>(&mut self, body: &'a str) -> &'a str
    {
        for (kind,code) in [(Interpolation::Line,'1'),(Interpolation::Clockwise,'2'),(Interpolation::Counterclockwise,'3')]
        {
            let entry = body.strip_prefix('G').map(|body| body.strip_prefix('0').unwrap_or(body));
            if let Some(rest) = entry.and_then(|entry| entry.strip_prefix(code)).filter(|rest| rest.starts_with(['X','Y','I','J']))
            {
                self.interpolation = Some(kind);
                return rest;
            }
        }
        body
    }

    fn flash(&mut self, target: Point) -> Result<()>
    {
        if self.region.is_some()
        {
            return Err(Error::Schema("Gerber region 안에서는 flash를 할 수 없습니다."));
        }
        let aperture = self.selected.and_then(|id| self.apertures.get(&id))
            .ok_or(Error::Schema("Gerber flash 전에 선언한 개구를 선택하십시오."))?;
        self.push_object(json!({"kind":"flash","center_mm":target,"aperture":aperture,
            "polarity":self.polarity(),"attributes":self.attributes.object}))
    }

    fn draw(&mut self, start: Point, target: Point, offsets: &[Option<&str>]) -> Result<()>
    {
        let kind = self.interpolation.ok_or(Error::Schema("그리기 전에 Gerber 보간 모드를 지정해야 합니다."))?;
        let edge = match kind
        {
            Interpolation::Line => json!({"kind":"line","start":start,"end":target}),
            _ => self.arc(start,target,offsets,matches!(kind,Interpolation::Counterclockwise))?,
        };
        if let Some(region) = self.region.as_mut()
        {
            if self.objects.len()+region.edges >= MAX_OPERATIONS
            {
                return Err(REPORT_LIMIT);
            }
            return region.push_edge(start,target,edge,self.report_limit-self.report_bytes);
        }
        let aperture = self.selected.and_then(|id| self.apertures.get(&id)).filter(|item| item.kind == 'C')
            .ok_or(Error::Unsupported("영역 밖의 Gerber draw는 원형 개구만 지원합니다."))?;
        self.push_object(json!({"kind":"stroke","edge":edge,"width_mm":aperture.size_mm[0],
            "polarity":self.polarity(),"attributes":self.attributes.object}))
    }

    fn arc(&self, start: Point, end: Point, offsets: &[Option<&str>], ccw: bool) -> Result<Value>
    {
        if !self.quadrant
        {
            return Err(Error::Unsupported("Gerber 원호에는 다중 사분면 G75가 필요합니다."));
        }
        let format = self.format.as_ref().ok_or(COORDINATE_ERROR)?;
        let unit = self.unit.ok_or(COORDINATE_ERROR)?;
        let center = [start[0]+format.coordinate(offsets[0],0,unit)?.unwrap_or(0.0),
            start[1]+format.coordinate(offsets[1],1,unit)?.unwrap_or(0.0)];
        let radius = distance(center,start);
        if radius <= 0.0 || (radius-distance(center,end)).abs() > 5e-6
        {
            return Err(Error::Geometry("Gerber 원호의 시작과 끝이 같은 반지름 위에 있지 않습니다."));
        }
        let degrees = |point: Point| (point[1]-center[1]).atan2(point[0]-center[0]).to_degrees();
        let (first,last) = (degrees(start),degrees(end));
        let mut sweep = if ccw {(last-first).rem_euclid(360.0)} else {-((first-last).rem_euclid(360.0))};
        if sweep.abs() < 1e-12
        {
            sweep = if ccw {360.0} else {-360.0};
        }
        Ok(json!({"kind":"arc","start":start,"end":end,"center":center,"radius":radius,"start_deg":first,"sweep_deg":sweep}))
    }

    fn finish_region(&mut self) -> Result<()>
    {
        let mut region = self.region.take().ok_or(Error::Schema("시작한 Gerber region이 없습니다."))?;
        region.finish_contour()?;
        if region.loops.is_empty()
        {
            return Err(Error::Unsupported("빈 Gerber region을 지원하지 않습니다."));
        }
        self.push_object(json!({"kind":"region","loops":region.loops,"polarity":self.polarity(),
            "attributes":self.attributes.object}))
    }

    fn polarity(&self) -> &'static str
    {
        if self.clear {"clear"} else {"dark"}
    }

    fn push_object(&mut self, object: Value) -> Result<()>
    {
        self.report_bytes += canonical_bytes(&object)?.len();
        if self.report_bytes > self.report_limit || self.objects.len() >= MAX_OPERATIONS
        {
            return Err(REPORT_LIMIT);
        }
        self.objects.push(object);
        Ok(())
    }

    fn finish(self) -> Result<Value>
    {
        let unit = self.unit.filter(|_| self.ended).ok_or(Error::Schema("Gerber 단위 또는 M02 종료가 누락됐습니다."))?;
        let format = self.format.ok_or(Error::Schema("Gerber 좌표 형식이 누락됐습니다."))?;
        let mut losses = Vec::new();
        if self.attributes.file.get(".FileFunction").and_then(|tag| tag.first()).is_some_and(|kind| kind == "Copper")
        {
            losses.extend(source_id_loss(&self.objects));
            losses.extend(attribute_loss(&self.objects,".N","cam_copper_net_unspecified",
                "동박 원문에 넷 속성이 없는 항목은 연결을 추정할 수 없습니다."));
        }
        Ok(json!({"schema":"rfad.gerber-read/0.1","unit":unit.label(),"coordinate_format":format.report(),
            "file_attributes":self.attributes.file,"objects":self.objects,"losses":losses}))
    }
}

fn aperture_number(value: &str) -> Option<u32>
{
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse().ok()
}

fn coordinate_words(mut words: &str) -> Result<[Option<&str>;5]>
{
    let mut fields = [None;5];
    while !words.is_empty()
    {
        let index = match words.as_bytes()[0]
        {
            b'X' => 0,
            b'Y' => 1,
            b'I' => 2,
            b'J' => 3,
            b'D' => 4,
            _ => return Err(COORDINATE_ERROR),
        };
        let value = &words[1..];
        let sign = usize::from(value.starts_with(['+','-']));
        let digits = value[sign..].bytes().take_while(|byte| byte.is_ascii_digit()).count();
        if digits == 0 || fields[index].is_some()
        {
            return Err(COORDINATE_ERROR);
        }
        let (word,rest) = value.split_at(sign+digits);
        fields[index] = Some(word);
        words = rest;
    }
    Ok(fields)
}

fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}
