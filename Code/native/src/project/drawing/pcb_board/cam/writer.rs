//! @brief Gerber X2와 XNC를 고정 세계 좌표의 명시 명령으로 기록한다.

use super::model::{Aperture, DrillSet, DrillShape, FILE_LIMIT, Grid, Path, Plot, Segment, Shape};
use crate::{Error, Result};
use std::collections::{BTreeMap,BTreeSet};
use std::fmt::Write;

/// @brief 그래픽과 객체 속성, 원호 방향과 각 영역의 내부 경계를 함께 기록한다.
pub(super) fn gerber(plot: &Plot) -> Result<Vec<u8>>
{
    let mut output = String::from("G04 TraceWave Studio explicit geometry; not manufacturing qualification*\n%FSLAX66Y66*%\n%MOMM*%\n");
    let project = field(&plot.project)?;
    let width = if plot.function == "Profile,NP" {"0.05"} else {"0.001"};
    write!(&mut output,"%TF.GenerationSoftware,TraceWave,Studio,0.1*%\n%TF.FileFunction,{}*%\n%TF.FilePolarity,{}*%\n%TF.SameCoordinates,{project}*%\n%LPD*%\n%ADD10C,{width}*%\nD10*\nG75*\n",
        plot.function,plot.polarity).expect("문자열 Gerber 헤더 쓰기");
    let mut code = 11;
    for object in &plot.objects
    {
        writeln!(&mut output,"%TOTraceWaveId,{}*%",field(&object.id)?).expect("문자열 Gerber 객체 쓰기");
        if let Some(net) = &object.net
        {
            writeln!(&mut output,"%TO.N,{}*%",field(net)?).expect("문자열 Gerber net 쓰기");
        }
        match &object.shape
        {
            Shape::Stroke {width,path} =>
            {
                aperture(&mut output,code,&Aperture::Circle(*width));
                code += 1;
                let [segment] = path.segments.as_slice() else
                {
                    return Err(Error::Integrity("Gerber 독립 트랙은 한 선분 또는 원호입니다."));
                };
                write!(&mut output,"G01*\n{}D02*\n",xy(path.start)).expect("문자열 트랙 시작점 쓰기");
                draw(&mut output,segment,false);
            }
            Shape::Flash {center,aperture:style} =>
            {
                aperture(&mut output,code,style);
                code += 1;
                writeln!(&mut output,"{}D03*",xy(*center)).expect("문자열 패드 중심점 쓰기");
            }
            Shape::Region(paths) =>
            {
                output.push_str("G36*\n");
                contours(&mut output,paths);
                output.push_str("G37*\n");
            }
            Shape::Outline(paths) => contours(&mut output,paths),
        }
        output.push_str("%TD*%\n");
        if output.len() > FILE_LIMIT
        {
            return Err(Error::Resource("개별 Gerber 파일이 16 MiB를 초과했습니다."));
        }
    }
    output.push_str("M02*\n");
    bytes(output)
}

/// @brief XNC 도구 표에는 도금 후 완성 지름과 슬롯 폭만 기록한다.
pub(super) fn xnc(set: &DrillSet) -> Result<Vec<u8>>
{
    let sizes = set.objects.iter().map(|record| record.width).collect::<BTreeSet<_>>();
    if sizes.is_empty() || sizes.len() > 99
    {
        return Err(Error::Resource("XNC 완성 치수 그룹의 유효 범위는 1~99입니다."));
    }
    let tools = sizes.into_iter().enumerate().map(|(index,size)| (size,index+1)).collect::<BTreeMap<_,_>>();
    let mut output = format!("M48\n; #@! TF.FileFunction,{}\n; #@! TF.GenerationSoftware,TraceWave,Studio,0.1\nMETRIC\n",set.function);
    for (&size,&tool) in &tools
    {
        writeln!(&mut output,"T{tool:02}C{}",decimal(size)).expect("문자열 XNC 완성 치수 쓰기");
    }
    output.push_str("%\n");
    for drill in &set.objects
    {
        writeln!(&mut output,"; #@! TOTraceWaveId,{}\nT{:02}",field(&drill.id)?,tools[&drill.width])
            .expect("문자열 XNC 원본 참조 쓰기");
        match drill.shape
        {
            DrillShape::Circle(center) =>
            {
                writeln!(&mut output,"G05\n{}",xnc_xy(center)).expect("문자열 XNC 홀 쓰기");
            }
            DrillShape::Slot {start,end} =>
            {
                writeln!(&mut output,"G00{}\nM15\nG01{}\nM16",xnc_xy(start),xnc_xy(end)).expect("문자열 XNC 슬롯 쓰기");
            }
        }
    }
    output.push_str("M30\n");
    bytes(output)
}

fn bytes(output: String) -> Result<Vec<u8>>
{
    if output.len() > FILE_LIMIT
    {
        return Err(Error::Resource("CAM 개별 파일이 16 MiB를 초과했습니다."));
    }
    Ok(output.into_bytes())
}

fn contours(output: &mut String, paths: &[Path])
{
    for path in paths
    {
        write!(output,"G01*\n{}D02*\n",xy(path.start)).expect("문자열 Gerber 외곽 시작점 쓰기");
        for segment in &path.segments
        {
            draw(output,segment,true);
        }
    }
}

fn draw(output: &mut String, segment: &Segment, line_mode: bool)
{
    match *segment
    {
        Segment::Line(end) =>
        {
            if line_mode
            {
                output.push_str("G01*\n");
            }
            writeln!(output,"{}D01*",xy(end)).expect("문자열 Gerber 직선 쓰기");
        }
        Segment::Arc {end,offset:[i,j],counterclockwise} =>
        {
            let mode = if counterclockwise {"G03"} else {"G02"};
            writeln!(output,"{mode}*\n{}I{i}J{j}D01*",xy(end)).expect("문자열 Gerber 원호 쓰기");
        }
    }
}

fn aperture(output: &mut String, code: usize, outline: &Aperture)
{
    let (shape,size) = match *outline
    {
        Aperture::Circle(diameter) => ("C",decimal(diameter)),
        Aperture::Rectangle([width,height]) => ("R",format!("{}X{}",decimal(width),decimal(height))),
    };
    writeln!(output,"%ADD{code}{shape},{size}*%\nD{code}*").expect("문자열 Gerber 조리개 쓰기");
}

fn xy([x,y]: Grid) -> String
{
    format!("X{x}Y{y}")
}

fn xnc_xy([x,y]: Grid) -> String
{
    format!("X{}Y{}",decimal(x),decimal(y))
}

/// @brief 부동소수점 재환산 없이 정수 1 nm를 소수점이 명시된 mm로 바꾼다.
fn decimal(value: i64) -> String
{
    let sign = if value < 0 {"-"} else {""};
    let value = value.unsigned_abs();
    format!("{sign}{}.{:06}",value/1_000_000,value%1_000_000)
}

/// @brief ASCII 제조 파일의 속성 안에서 한글, 구분 문자와 제어 문자를 보존한다.
fn field(value: &str) -> Result<String>
{
    if value.chars().count() > 8192
    {
        return Err(Error::Resource("CAM 속성 문자열 길이가 상한을 초과했습니다."));
    }
    let mut result = String::new();
    for ch in value.chars()
    {
        if !ch.is_ascii() || ch.is_control() || matches!(ch,'%' | '*' | ',' | '\\')
        {
            let value = u32::from(ch);
            if value <= 0xffff
            {
                write!(&mut result,"\\u{value:04X}").expect("Gerber Unicode escape 쓰기");
            }
            else
            {
                write!(&mut result,"\\U{value:08X}").expect("Gerber Unicode escape 쓰기");
            }
        }
        else
        {
            result.push(ch);
        }
    }
    Ok(result)
}
