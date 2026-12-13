//! @brief 목표의 저장 원문과 단위·표본·출처를 공개 편집 필드에 투영한다.

use super::{MAX_SAMPLES,rows};
use crate::project::editor_read::display_quantity;
use crate::{Error,Result};
use serde_json::{Value,json};

#[cfg(test)]
mod tests;

pub(super) const FREQUENCY_UNITS: &[&str] = &["Hz","kHz","MHz","GHz"];
pub(super) const QUANTITIES: &[(&str,&str,&str)] = &[
    ("band.start","대역 시작","frequency"),("band.end","대역 끝","frequency"),
    ("band.reference","기준 주파수","frequency"),("reference_impedance","기준 임피던스","impedance"),
];
pub(super) const OBSERVATION: &[(&str,&str)] = &[
    ("frequency","관측 주파수 (예: 2.45 GHz)"),
    ("theta_deg","관측 theta (deg, +Z 기준)"),
    ("phi_deg","관측 phi (deg, +X에서 +Y 방향)"),
    ("polarization","관측 편파"),
    ("minimum_gain_dbi","관측 방향 최소 실현 이득 (dBi)"),
];
pub(super) const COMPONENTS: &[(&str,&str)] = &[
    ("total","총 전계"),("theta","Etheta"),("phi","Ephi"),("rhcp","RHCP (openEMS)"),("lhcp","LHCP (openEMS)"),
];

pub(super) struct Metric
{
    pub(super) name: &'static str,
    pub(super) label: &'static str,
    pub(super) operator: &'static str,
    pub(super) unit: &'static str,
    pub(super) minimum: Option<f64>,
    pub(super) maximum: f64,
}

pub(super) const METRICS: &[Metric] = &[
    Metric {name:"s11_db",label:"S11",operator:"le",unit:"dB",minimum:None,maximum:0.0},
    Metric {name:"radiation_efficiency",label:"방사 효율",operator:"ge",unit:"1",minimum:Some(0.0),maximum:1.0},
    Metric {name:"total_efficiency",label:"전체 효율",operator:"ge",unit:"1",minimum:Some(0.0),maximum:1.0},
    Metric {name:"fractional_bandwidth",label:"비대역폭",operator:"ge",unit:"1",minimum:Some(0.0),maximum:2.0},
];

pub(super) fn quantity(value: Option<f64>, dimension: &str, unit: &str, status: &str, sources: &Value) -> Value
{
    json!({"value_si":value,"dimension":dimension,"display_unit":unit,"status":status,"source_refs":sources})
}

pub(super) fn blank() -> Value
{
    let frequency = quantity(None,"frequency","GHz","missing",&json!([]));
    json!({"id":null,"revision_id":null,"name":"","physical_mode":"radiating_rf",
        "band":{"start":frequency,"end":frequency,"reference":frequency,"sampling":{"kind":"linear","count":null}},
        "port_id":null,"reference_impedance":quantity(None,"impedance","ohm","missing",&json!([])),
        "criteria":[],"source_refs":[]})
}

pub(super) fn quantity_at<'a>(target: &'a Value, key: &str) -> &'a Value
{
    if let Some(key) = key.strip_prefix("band.")
    {
        &target["band"][key]
    }
    else
    {
        &target[key]
    }
}

pub(super) fn put_quantity(target: &mut Value, key: &str, value: Value)
{
    if let Some(key) = key.strip_prefix("band.")
    {
        target["band"][key] = value;
    }
    else
    {
        target[key] = value;
    }
}

fn field(key: &str, label: &str, value: Value, editor: &str, choices: &[(&str,&str)], readonly: bool) -> Value
{
    let mut result = json!({"key":key,"label":label,"value":value,"editor":editor,"choices":
        choices.iter().map(|(value,label)| json!({"value":value,"label":label})).collect::<Vec<_>>(),"readonly":readonly});
    if editor == "string_lines"
    {
        result["multiline"] = json!(true);
    }
    if readonly
    {
        result["advanced"] = json!(true);
    }
    result
}

fn text(key: &str, label: &str, value: Value) -> Value
{
    field(key,label,value,"text",&[],false)
}

fn readonly(key: &str, label: &str, value: Value) -> Value
{
    field(key,label,value,"text",&[],true)
}

fn lines(key: &str, label: &str, value: Value, readonly: bool) -> Value
{
    field(key,label,value,"string_lines",&[],readonly)
}

fn help(mut field: Value, message: &str) -> Value
{
    field["help"] = json!(message);
    field
}

fn quantity_fields(target: &Value, key: &str, label: &str, dimension: &str) -> Result<Vec<Value>>
{
    let raw = quantity_at(target,key);
    let (number,unit,note) = display_quantity(raw,None)?;
    let units: &[&str] = if dimension == "frequency"
    {
        FREQUENCY_UNITS
    }
    else
    {
        &["ohm"]
    };
    let choices = units.iter().map(|unit| (*unit,*unit)).collect::<Vec<_>>();
    let mode = if raw["value_si"].is_null()
    {
        "missing"
    }
    else
    {
        "value"
    };
    Ok(vec![
        field(&format!("{key}.mode"),&format!("{label} 입력"),json!(mode),"choice",&[("value","직접 입력"),("missing","미정")],false),
        text(&format!("{key}.value"),label,json!(number)),
        help(field(&format!("{key}.unit"),&format!("{label} 단위"),json!(unit),"choice",&choices,false),
            "단위만 바꾸면 물리값을 유지합니다. 숫자와 단위를 함께 바꾸면 새 입력값을 적용합니다."),
        readonly(&format!("{key}.status"),&format!("{label} 입력 상태"),raw["status"].clone()),
        lines(&format!("{key}.source_refs"),&format!("{label} 출처"),raw["source_refs"].clone(),true),
        readonly(&format!("{key}.display_note"),&format!("{label} 표시 안내"),json!(note)),
    ])
}

pub(super) fn number_text(value: &Value) -> Result<String>
{
    String::from_utf8(crate::canonical::catalog_bytes(value)?).map_err(|_| Error::Integrity("목표의 숫자 표시를 읽을 수 없습니다."))
}

pub(super) fn explicit_lines(sampling: &Value) -> Result<Vec<String>>
{
    rows(&sampling["frequencies"]).iter().map(|raw| {
        let (number,unit,_) = display_quantity(raw,None)?;
        Ok(format!("{number} {unit}"))
    }).collect()
}

fn index_ranges(indices: &[usize]) -> String
{
    let mut spans: Vec<(usize,usize)> = Vec::new();
    for &index in indices
    {
        if let Some((_,last)) = spans.last_mut() && *last+1 == index
        {
            *last = index;
        }
        else
        {
            spans.push((index,index));
        }
    }
    spans.into_iter().map(|(first,last)| {
        if first == last
        {
            first.to_string()
        }
        else
        {
            format!("{first}-{last}")
        }
    }).collect::<Vec<_>>().join(",")
}

/// @brief 같은 번호 묶음을 공개 출처 문자열과 데스크톱의 구조화한 출처 표시에 사용한다.
fn sample_groups(sampling: &Value) -> Vec<(&Value, &Value, &Value, Vec<usize>)>
{
    let mut groups: Vec<(&Value,&Value,&Value,Vec<usize>)> = Vec::new();
    for (index,row) in rows(&sampling["frequencies"]).iter().enumerate()
    {
        let status = &row["status"];
        let unit = &row["display_unit"];
        let refs = &row["source_refs"];
        if let Some((_,_,_,indices)) = groups.iter_mut().find(|(a,b,c,_)| *a == status && *b == unit && *c == refs)
        {
            indices.push(index+1);
        }
        else
        {
            groups.push((status,unit,refs,vec![index+1]));
        }
    }
    groups
}

/// @brief 화면용 번호 범위와 단위를 원본 출처에서 분리하고 사용자 문자는 그대로 전달한다.
pub(super) fn desktop_sample_groups(sampling: &Value) -> Value
{
    Value::Array(sample_groups(sampling).into_iter().map(|(status, unit, refs, indices)|
    {
        json!({"range":index_ranges(&indices).replace('-', "~"), "status":status, "unit":unit, "source_refs":refs})
    }).collect())
}

/// @brief 공개 편집 서비스의 번호와 구분자 형식을 유지한다.
fn provenance(sampling: &Value) -> Vec<String>
{
    let mut result = Vec::new();
    for (status,unit,refs,indices) in sample_groups(sampling)
    {
        let label = index_ranges(&indices);
        let status = status.as_str().unwrap_or_default();
        let unit = unit.as_str().unwrap_or_default();
        result.push(format!("{label}: {status} / {unit}"));
        result.extend(rows(refs).iter().filter_map(Value::as_str).map(|value| format!("{label}: {value}")));
    }
    result
}

/// @brief 원본 형상 선택, 수량의 표시 단위와 읽기 전용 출처를 한 응답으로 구성한다.
pub(super) fn fields_for(document: &Value, target: &Value) -> Result<Vec<Value>>
{
    let mut fields = vec![text("name","목표 이름",target["name"].clone()),
        readonly("physical_mode","물리 모드",target["physical_mode"].clone())];
    for (key,label,dimension) in QUANTITIES
    {
        fields.extend(quantity_fields(target,key,label,dimension)?);
    }
    let mut ports = vec![("","미정")];
    ports.extend(rows(&document["ports"]).iter().filter_map(|row| Some((row["id"].as_str()?,row["name"].as_str()?))));
    fields.push(field("port_id","평가 포트",json!(target["port_id"].as_str().unwrap_or_default()),"choice",&ports,false));
    fields.push(help(text("reference_plane","목표 평가 기준면",json!(target["reference_plane"].as_str().unwrap_or_default())),
        "빈칸은 미정입니다. 입력하면 평가할 복소 자료의 기준면 이름과 정확히 일치해야 합니다."));
    for (key,label) in OBSERVATION
    {
        let path = format!("observation.{key}");
        let current = &target["observation"][*key];
        let mut row = if *key == "polarization"
        {
            let choices = [("","미정")].into_iter().chain(COMPONENTS.iter().copied()).collect::<Vec<_>>();
            field(&path,label,json!(current.as_str().unwrap_or_default()),"choice",&choices,false)
        }
        else
        {
            let value = match (*key,current.is_null())
            {
                (_,true) => String::new(),
                ("frequency",false) =>
                {
                    let (number,unit,_) = display_quantity(current,None)?;
                    format!("{number} {unit}")
                }
                _ => number_text(current)?,
            };
            text(&path,label,json!(value))
        };
        row["advanced"] = json!(true);
        fields.push(row);
    }
    let sampling = &target["band"]["sampling"];
    let count = sampling["count"].as_u64().map(|count| count.to_string()).unwrap_or_default();
    fields.extend([
        field("sampling.kind","주파수 표본 방식",sampling["kind"].clone(),"choice",&[("linear","등간격"),("explicit","명시 표본")],false),
        text("sampling.count","등간격 표본 수",json!(count)),
        help(lines("sampling.explicit","명시 주파수 표본",json!(explicit_lines(sampling)?),false),
            "한 줄에 숫자와 단위를 입력하십시오. 예: 2400 MHz. 입력 순서는 오름차순이며 표본은 목표 대역 안에 있어야 합니다."),
        lines("sampling.provenance","명시 표본 입력 상태와 출처",json!(provenance(sampling)),true),
    ]);
    for metric in METRICS
    {
        let prefix = format!("criteria.{}",metric.name);
        let original = rows(&target["criteria"]).iter().find(|row| row["metric"] == metric.name);
        let limit = original.map(|row| &row["limit"]);
        let value = limit.and_then(|row| row.get("value")).filter(|raw| !raw.is_null());
        let mode = match (limit,value)
        {
            (None,_) => "absent",
            (_,None) => "missing",
            _ => "value",
        };
        let comparison = if metric.operator == "le"
        {
            "이하"
        }
        else
        {
            "이상"
        };
        let label = metric.label;
        fields.extend([
            field(&format!("{prefix}.mode"),&format!("{label} 목표"),json!(mode),"choice",
                &[("absent","지정 안 함"),("missing","미정"),("value","직접 입력")],false),
            text(&format!("{prefix}.value"),&format!("{label} 한계 ({}, {comparison})",metric.unit),
                json!(value.map(number_text).transpose()?.unwrap_or_default())),
            readonly(&format!("{prefix}.operator"),&format!("{label} 비교"),json!(comparison)),
            readonly(&format!("{prefix}.unit"),&format!("{label} 단위"),json!(metric.unit)),
            readonly(&format!("{prefix}.status"),&format!("{label} 입력 상태"),json!(limit.and_then(|row| row["status"].as_str()).unwrap_or("not_set"))),
            lines(&format!("{prefix}.source_refs"),&format!("{label} 출처"),json!(limit.map_or(&[][..],|row| rows(&row["source_refs"]))),true),
        ]);
    }
    fields.push(lines("source_refs","목표 출처와 변경 사유",target["source_refs"].clone(),true));
    Ok(fields)
}

pub(super) fn summary(target: &Value) -> Result<String>
{
    let (start,start_unit,_) = display_quantity(&target["band"]["start"],None)?;
    let (end,end_unit,_) = display_quantity(&target["band"]["end"],None)?;
    Ok(format!("{start} {start_unit} ~ {end} {end_unit}"))
}

pub(super) fn status(target: &Value) -> Value
{
    let mut status = crate::project::target_input_status(target);
    let explicit = rows(&target["band"]["sampling"]["frequencies"]);
    let limits = rows(&target["criteria"]).iter().map(|row| &row["limit"]);
    let quantities = QUANTITIES.iter().map(|(key,_,_)| quantity_at(target,key)).chain(explicit).chain(limits);
    let mut counts = [0;4];
    let keys = ["user_entered","source_default","estimated","missing"];
    for quantity in quantities
    {
        if let Some(index) = keys.iter().position(|key| quantity["status"] == *key)
        {
            counts[index] += 1;
        }
    }
    let origins = keys.into_iter().zip(counts).map(|(key,count)| (key.to_owned(),json!(count))).collect::<serde_json::Map<_,_>>();
    status["input_origins"] = json!(origins);
    status["has_estimated_inputs"] = json!(counts[2] > 0);
    status["has_source_defaults"] = json!(counts[1] > 0);
    status["explicit_sample_count"] = json!(explicit.len().min(MAX_SAMPLES));
    status["summary"] = json!(format!("미평가. 추정 입력 {}개, 자료 기본값 {}개, 미정 조건 {}개",
        counts[2],counts[1],rows(&status["missing_conditions"]).len()));
    status
}
