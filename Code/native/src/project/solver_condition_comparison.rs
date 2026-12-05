//! @brief 두 개정의 급전, 설치 구성과 정합 입력을 같은 단위로 비교한다.

use super::{design_validation::scalar, network_import::{NETWORK_LIBRARY, quantity::unit_scale},
    result_conditions::display_significant_number};
use crate::{Error, Result, physical_setup};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PAGE_SIZE: usize = 120;
type Key = (&'static str, String, String);

/// @brief 저장 개정의 수량을 코드에서 지정한 단위로 변환하되 미정 상태를 유지한다.
fn quantity(document: &Value, original: &Value, dimension: &str, unit: &str) -> Result<Value>
{
    let scale = unit_scale(unit,dimension).ok_or(Error::Unit("해석 조건 수량의 표시 단위가 다릅니다."))?;
    Ok(scalar(document,original,dimension)?.map(|value| format!("{} {unit}",display_significant_number(value/scale,17))).into())
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn values(document: &Value) -> Result<BTreeMap<Key,Value>>
{
    let model = physical_setup::model(document)?;
    let active = &model["active_scenario_id"];
    let scenario = rows(&model["scenarios"]).iter().find(|item| &item["id"] == active);
    let mut output = BTreeMap::new();
    let mut add = |section,identity: &str,key: &str,name: &str,label: &str,value| {
        output.insert((section,identity.to_owned(),key.to_owned()),json!({"name":name,"label":label,"value":value}));
    };
    add("installation","","scenario","설치","활성 구성",scenario.map_or(json!("기판 단독"), |row| row["name"].clone()));
    for port in rows(&document["ports"])
    {
        let identity = port["id"].as_str().unwrap_or_default();
        let name = port["name"].as_str().unwrap_or_default();
        for (key,label) in [("reference_plane","기준면"),("direction","방향"),("polarity","극성"),
            ("positive_geometry_id","신호 도체"),("reference_geometry_id","기준 도체")]
        {
            add("port",identity,key,name,label,port[key].clone());
        }
        add("port",identity,"resistance",name,"저항",quantity(document,&port["resistance"],"impedance","ohm")?);
        for (bound,label) in [("min","유효 대역 시작"),("max","유효 대역 끝")]
        {
            add("port",identity,&format!("validity_hz.{bound}"),name,label,quantity(document,&port["validity_hz"][bound],"frequency","Hz")?);
        }
        for (end,label) in [("start","급전 시작"),("stop","급전 끝")]
        {
            for ((axis,uppercase),original) in [("x","X"),("y","Y"),("z","Z")].into_iter().zip(rows(&port["excitation_box"][end]))
            {
                add("port",identity,&format!("excitation_box.{end}.{axis}"),name,&format!("{label} {uppercase}"),
                    quantity(document,original,"length","mm")?);
            }
        }
    }
    let parts = rows(&model["parts"]).iter().filter(|row| &row["scenario_id"] == active);
    for row in rows(&model["surfaces"]).iter().chain(parts)
    {
        let identity = row["id"].as_str().unwrap_or_default();
        let name = row["name"].as_str().unwrap_or_default();
        for (key,label) in [("kind","종류"),("include_in_em","해석 포함"),("material_id","재료"),
            ("coverage","피복"),("side","배치 면")]
        {
            if let Some(value) = row.get(key)
            {
                add("installation",identity,key,name,label,value.clone());
            }
        }
        for (key,label) in [("x","X"),("y","Y"),("z","Z"),("width","폭"),("height","길이"),("depth","깊이"),
            ("thickness","두께"),("case_thickness","케이스 두께"),("offset","이격")]
        {
            if let Some(value) = row.get(key)
            {
                add("installation",identity,key,name,label,quantity(document,value,"length","mm")?);
            }
        }
        if let Some(yaw) = row.get("yaw")
        {
            add("installation",identity,"yaw",name,"회전",quantity(document,yaw,"angle","deg")?);
        }
        if row["step"].is_object()
        {
            add("installation",identity,"step",name,"STEP 원본 해시",row["step"]["sha256"].clone());
        }
    }
    for row in rows(&document["extensions"][NETWORK_LIBRARY]["circuits"])
    {
        let identity = row["id"].as_str().unwrap_or_default();
        let name = row["name"].as_str().unwrap_or_default();
        let definition = &row["definition"];
        for (key,label) in [("input_reference_plane","입력 기준면"),("load_reference_plane","부하 기준면")]
        {
            add("matching",identity,key,name,label,definition[key].clone());
        }
        for element in rows(&definition["elements"])
        {
            let element_id = element["id"].as_str().unwrap_or_default();
            let element_name = element["name"].as_str().unwrap_or_default();
            let original = &element["value"];
            let dimension = match element["kind"].as_str()
            {
                Some("R") => "impedance",
                Some("L") => "inductance",
                Some("C") => "capacitance",
                _ => return Err(Error::Unsupported("정합 조건에서 지원하지 않는 회로 소자입니다.")),
            };
            let unit = original["display_unit"].as_str().ok_or(Error::Unit("정합 소자의 원래 표시 단위가 필요합니다."))?;
            add("matching",identity,&format!("elements.{element_id}.value"),name,&format!("{element_name} 값"),
                quantity(document,original,dimension,unit)?);
            for (key,label) in [("connection","연결"),("state","상태")]
            {
                add("matching",identity,&format!("elements.{element_id}.{key}"),name,&format!("{element_name} {label}"),element[key].clone());
            }
        }
    }
    Ok(output)
}

/// @brief 값이 달라진 필드만 안정된 순서로 열거하고 요청 위치의 한 페이지를 반환한다.
pub(super) fn compare(current: &Value, source: &Value, offset: usize) -> Result<Value>
{
    let current = values(current)?;
    let source = values(source)?;
    let keys = current.keys().chain(source.keys()).collect::<BTreeSet<_>>();
    let mut count = 0;
    let mut items = Vec::new();
    for key in keys
    {
        let left = current.get(key);
        let right = source.get(key);
        if left == right
        {
            continue;
        }
        if count >= offset && items.len() < PAGE_SIZE
        {
            let row = left.or(right).expect("비교에 한 쪽 원본이 필요합니다.");
            items.push(json!({"section":key.0,"id":key.1,"key":key.2,
                "name":row["name"],"label":row["label"],"current":left.map(|row| &row["value"]),
                "source":right.map(|row| &row["value"]),"current_exists":left.is_some(),"source_exists":right.is_some()}));
        }
        count += 1;
    }
    Ok(json!({"items":items,"total":count,"next_offset":(offset+PAGE_SIZE < count).then_some(offset+PAGE_SIZE)}))
}
