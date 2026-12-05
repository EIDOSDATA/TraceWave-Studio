//! @brief ODB++ 원문의 부품·단자, 실장 면과 실제 PCB 접촉 위치를 대응한다.

use super::syntax::{Layer,decimal_integer,reference_index,words};
use super::super::manufacturing::{Contacts,angle_remainder,distance,number,point,value_point};
use super::super::MAX_REPORT_BYTES;
use super::{Archive,Error,Result,scale};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const MAX_COMPONENTS: usize = 32;

/// @brief 소스의 실제 패키지와 EDA 핀 그룹을 확인하고 도금 홀의 공용 패드를 구분한다.
pub(super) fn inspect(archive: &mut Archive<'_>, base: &str, layers: &[Layer<'_>], eda: &str, kicad: bool, contacts: &Contacts)
    -> Result<Vec<Value>>
{
    let mut groups = BTreeMap::new();
    let mut packages = 0;
    for (index,line) in eda.lines().enumerate()
    {
        match words(line).as_slice()
        {
            ["PKG",..] => packages += 1,
            ["SNT","TOP",side @ ("T" | "B"),component,terminal] =>
            {
                groups.entry((*side,*component,*terminal)).and_modify(|slot| *slot = None).or_insert(Some(index as u64));
            }
            _ => {}
        }
    }
    if packages == 0
    {
        return Ok(Vec::new());
    }
    let through: BTreeSet<_> = contacts.holes.iter().flat_map(|row| row["pads"].as_array().into_iter().flatten())
        .filter_map(Value::as_str).collect();
    let mut pads = BTreeMap::<_,Vec<_>>::new();
    for pad in &contacts.pads
    {
        if let (Some(source),Some(group)) = (pad["source_id"].as_str(),pad["group"].as_u64()) && !through.contains(source)
        {
            pads.entry(group).or_default().push((source,value_point(&pad["center_mm"])));
        }
    }
    let mut output = Vec::new();
    let mut known = BTreeSet::new();
    let mut pin_bytes = 0;
    for layer in layers
    {
        let (side,flag,side_code) = match layer.name.as_str()
        {
            "comp_+_top" => ("top","N","T"),
            "comp_+_bot" => ("bottom","M","B"),
            _ => continue,
        };
        if layer.kind != Some("COMPONENT") || layer.context != Some("BOARD")
        {
            continue;
        }
        let path = format!("{base}layers/{}/components",layer.name);
        if !archive.has(&path)
        {
            continue;
        }
        let text = archive.read_text(&path)?;
        let mut units = text.lines().filter_map(|line| line.strip_prefix("UNITS=").map(str::trim));
        let Some(factor) = units.next().filter(|_| units.next().is_none()).and_then(scale) else
        {
            continue;
        };
        let mut occurrence = 0;
        let mut current = None;
        for line in text.lines()
        {
            let row = words(line);
            if row.first() == Some(&"CMP")
            {
                current = None;
                let id = occurrence.to_string();
                occurrence += 1;
                let ["CMP",pkg,x,y,angle,transform,reference,_] = row.as_slice() else
                {
                    continue;
                };
                if reference_index(pkg).is_none_or(|index| index >= packages) || *transform != flag
                    || (kicad && reference.strip_prefix("UNNAMED").is_some_and(decimal_integer))
                {
                    continue;
                }
                let (Some(center),Some(angle)) = (point(Some(x),Some(y),factor),number(Some(angle),1.0)) else
                {
                    continue;
                };
                if output.len() >= MAX_COMPONENTS || !known.insert((*reference).to_owned())
                {
                    return Ok(Vec::new());
                }
                current = Some((output.len(),id));
                output.push(json!({"source_id":format!("component:{reference}"),"reference":reference,"side":side,
                    "origin_mm":center,"rotation_deg":angle_remainder(-angle),"value":null,"pins":[]}));
            }
            else if let Some((index,id)) = &current
            {
                match row.as_slice()
                {
                    ["PRP","Value",..] =>
                    {
                        if let Some(value) = line.trim().strip_prefix("PRP Value '").and_then(|line| line.strip_suffix('\''))
                            .filter(|value| !value.is_empty() && !value.contains('\''))
                        {
                            output[*index]["value"] = json!(value);
                        }
                    }
                    ["TOP",terminal,x,y,_,_,_,_,number] =>
                    {
                        let group = groups.get(&(side_code,id.as_str(),*terminal)).copied().flatten();
                        if let (Some(group),Some(center)) = (group,point(Some(x),Some(y),factor))
                        {
                            let pins = output[*index]["pins"].as_array_mut().expect("실장 단자 목록이 필요합니다.");
                            for (source,pad_center) in pads.get(&group).into_iter().flatten()
                            {
                                if distance(center,*pad_center) <= 1e-6
                                {
                                    // @brief 같은 원문 단자가 반복돼도 공개 보고서 상한을 넘어 메모리에 쌓지 않는다.
                                    pin_bytes += source.len()+number.len()+side.len()+32;
                                    if pin_bytes > MAX_REPORT_BYTES
                                    {
                                        return Err(Error::Resource("ODB++ 실장 단자가 제조 보고서 크기 한도를 초과했습니다."));
                                    }
                                    pins.push(json!({"source_id":source,"number":number,"side":side}));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(output)
}
