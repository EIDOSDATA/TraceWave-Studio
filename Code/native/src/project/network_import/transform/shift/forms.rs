//! @brief 공개 기준면 입력 표에서 명시한 좌표, 전파값과 분산표를 읽는다.

use super::{BTreeMap, Candidate, Problem, Value, has_fields, json};
use super::super::super::text;

const LINES: &str = "options.line_table";
const MODES: &str = "options.mode_table";

pub(super) fn normalized(source: &Value, options: &Value) -> Candidate<Value>
{
    if !has_fields(options,&["operation","line_table"]) && !has_fields(options,&["operation","line_table","mode_table"])
    {
        return Ok(options.clone());
    }
    let line_table = options["line_table"].as_str().filter(|value| value.chars().count() <= 2048)
        .ok_or(Problem::new("E_SCHEMA","이동할 포트의 선로 조건을 확인하십시오.",LINES))?;
    let ports = source["port_ids"].as_array().ok_or(Problem::new("E_HASH","원래 포트 축이 없습니다.",LINES))?;
    let mut mode_tables = mode_tables(options.get("mode_table"),ports.len())?;
    let mut lines = Vec::new();
    for line in line_table.lines().filter(|line| !line.trim().is_empty())
    {
        let fields: [&str;5] = line.splitn(5,'|').map(str::trim).collect::<Vec<_>>().try_into()
            .map_err(|_| Problem::new("E_SCHEMA","포트, 거리, 전파값, 감쇠와 기준면의 다섯 열이 필요합니다.",LINES))?;
        let [port,distance,velocity,loss,plane] = fields;
        let port = port_number(port,ports.len(),LINES)?;
        let mut row = json!({"port_id":ports[port],"reference_plane":plane});
        if distance.contains('>')
        {
            row["segment"] = segment(distance)?;
        }
        else
        {
            row["length_mm"] = json!(number(distance,LINES)?);
        }
        if let Some(name) = delimited(velocity,"MODE(")
        {
            if loss != "-"
            {
                return Err(Problem::new("E_SCHEMA","MODE 포트의 감쇠 열에는 -를 입력하십시오.",MODES));
            }
            let mut table = mode_tables.remove(&port)
                .ok_or(Problem::new("E_SCHEMA","MODE 포트의 분산 표가 필요합니다.",MODES))?;
            table["mode"] = json!(format!("mode:{name}"));
            row["modal"] = table;
        }
        else if let Some(geometry) = delimited(velocity,"TE10(")
        {
            let dims = vector(geometry,LINES)?;
            if number(loss,LINES)? != 0.0
            {
                return Err(Problem::new("E_SCHEMA","TE10 도파관의 감쇠 열에는 0을 입력하십시오.",LINES));
            }
            row["waveguide"] = json!({"width_mm":dims[0],"height_mm":dims[1],"epsilon_r":dims[2]});
        }
        else
        {
            row["phase_velocity_m_per_s"] = json!(number(velocity,LINES)?);
            row["attenuation_db_per_m"] = json!(number(loss,LINES)?);
        }
        lines.push(row);
    }
    if !mode_tables.is_empty()
    {
        return Err(Problem::new("E_SCHEMA","이동할 MODE 포트에 연결되지 않은 분산표가 있습니다.",MODES));
    }
    Ok(json!({"operation":"shift_plane","lines":lines}))
}

fn port_number(value: &str, count: usize, field: &'static str) -> Candidate<usize>
{
    value.parse::<usize>().ok().filter(|port| (1..=count).contains(port) && port.to_string() == value)
        .map(|port| port - 1).ok_or(Problem::new("E_SCHEMA","현재 자료의 포트 번호를 입력하십시오.",field))
}

fn mode_tables(input: Option<&Value>, count: usize) -> Candidate<BTreeMap<usize,Value>>
{
    let Some(input) = input else
    {
        return Ok(BTreeMap::new());
    };
    let rows = input.as_str().filter(|value| value.len() <= 512 * 1024)
        .ok_or(Problem::new("E_RESOURCE","분산표는 최대 512 KiB의 텍스트여야 합니다.",MODES))?;
    let mut tables = BTreeMap::<usize,Value>::new();
    for line in rows.lines().filter(|line| !line.trim().is_empty())
    {
        let parts = line.split('|').map(str::trim).collect::<Vec<_>>();
        match parts.as_slice()
        {
            [port,wave,sign,source] =>
            {
                let port = port_number(port,count,MODES)?;
                if tables.contains_key(&port) || !matches!(*sign,"+" | "-") || source.is_empty()
                {
                    return Err(Problem::new("E_SCHEMA","각 포트에 파 정의, 부호와 출처를 한 번 입력하십시오.",MODES));
                }
                let table = json!({"wave_definition":wave,"phasor_convention":format!("exp({sign}j*omega*t)"),
                    "source":source,"samples":[]});
                tables.insert(port,table);
            }
            [port,hz,alpha,beta,z0] =>
            {
                let port = port_number(port,count,MODES)?;
                let samples = tables.get_mut(&port).and_then(|table| table["samples"].as_array_mut())
                    .ok_or(Problem::new("E_SCHEMA","수치 표본 앞에 해당 포트의 분산 출처를 입력하십시오.",MODES))?;
                if samples.len() >= 1001
                {
                    return Err(Problem::new("E_RESOURCE","포트별 분산표는 최대 1001개 주파수입니다.",MODES));
                }
                samples.push(json!([number(hz,MODES)?,number(alpha,MODES)?,number(beta,MODES)?,number(z0,MODES)?]));
            }
            _ => return Err(Problem::new("E_SCHEMA","분산표의 출처 행 또는 주파수별 네 수치를 입력하십시오.",MODES)),
        }
    }
    Ok(tables)
}

fn segment(input: &str) -> Candidate<Value>
{
    let [from,to,outward]: [&str;3] = input.split('>').collect::<Vec<_>>().try_into()
        .map_err(|_| Problem::new("E_SCHEMA","현재 점, 새 점과 바깥 방향의 XYZ를 입력하십시오.",LINES))?;
    Ok(json!({"from_mm":vector(from,LINES)?,"to_mm":vector(to,LINES)?,"outward":vector(outward,LINES)?}))
}

fn vector(value: &str, field: &'static str) -> Candidate<[f64;3]>
{
    let [x,y,z]: [&str;3] = value.split(',').map(str::trim).collect::<Vec<_>>().try_into()
        .map_err(|_| Problem::new("E_SCHEMA","쉼표로 구분한 세 수치를 입력하십시오.",field))?;
    Ok([number(x,field)?,number(y,field)?,number(z,field)?])
}

fn number(value: &str, field: &'static str) -> Candidate<f64>
{
    text::number(value,0).map_err(|problem| Problem::new(problem.code,problem.message,field))
}

fn delimited<'a>(value: &'a str, prefix: &str) -> Option<&'a str>
{
    value.strip_prefix(prefix)?.strip_suffix(')')
}
