//! @brief 사용자 제조 프로필과 PCB 금지 영역에서 실제 측정 가능한 강제 한계를 검사한다.

use super::connectivity::{Contacts, ViaMeasure};
use super::geometry::{Board, Footprint};
use super::{Check, Report, Status, error_message, id, rows};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const RULES: [(&str,&str); 6] = [
    ("minimum_width","최소 도체 폭"),
    ("minimum_clearance","다른 net의 최소 간격"),
    ("minimum_edge_clearance","도체-기판 외곽 최소 거리"),
    ("minimum_tool_hole","최소 공구 드릴 지름"),
    ("minimum_annular_ring","공구 드릴 기준 최소 환형 링"),
    ("maximum_via_aspect_ratio","최대 관통 비아 종횡비"),
];

/// @brief 목표가 선택한 제조 프로필을 적용하고 미정 도체에서 성급히 합격을 결정하지 않는다.
pub(super) fn evaluate(profiles: &[&Value], board: Option<&Board>, shapes: &[Footprint<'_>], contacts: &Contacts<'_>,
    vias: &BTreeMap<&str,ViaMeasure>, unknown: &[&str], report: &mut Report<'_>) -> Result<()>
{
    for profile in profiles
    {
        for (key,label) in RULES
        {
            let mut limit = profile["rules"][key].clone();
            let mut sources = Vec::new();
            for source in rows(&limit["source_refs"]).iter().chain(rows(&profile["source_refs"]))
            {
                if !sources.contains(source)
                {
                    sources.push(source.clone());
                }
            }
            limit["source_refs"] = json!(sources);
            let path = format!("manufacturing_profiles.{}.rules.{key}",id(profile));
            let check = |objects,location| Check::new(key,"",objects,vec![path.clone()]).location(location)
                .details(json!({"profile_id":profile["id"],"version":profile["version"],"label":label}));
            let maximum = key == "maximum_via_aspect_ratio";
            let unit = if maximum {"1"} else {"mm"};
            if limit["value_si"].is_null()
            {
                report.limit(check(vec![],None),None,&limit,maximum,unit,0.0)?;
                continue;
            }
            let mut applicable = false;
            if key == "minimum_clearance"
            {
                for pair in &contacts.pairs
                {
                    let (a,b) = (&shapes[pair.left],&shapes[pair.right]);
                    let (left,right) = (&a.source["net_id"],&b.source["net_id"]);
                    if !left.is_null() && left == right
                    {
                        continue;
                    }
                    applicable = true;
                    let measured = (!pair.uncertain && !left.is_null() && !right.is_null()).then_some(pair.distance);
                    report.limit(check(vec![id(a.source),id(b.source)],Some(pair.location)),measured,&limit,false,unit,
                        a.guard.max(b.guard))?;
                }
            }
            else
            {
                for shape in shapes
                {
                    let identity = id(shape.source);
                    let via = shape.source["kind"] == "via";
                    let mut location = None;
                    let measured = match key
                    {
                        "minimum_width" if !via => shape.width,
                        "minimum_edge_clearance" => board.and_then(|board| board.clearance(shape)).map(|(distance,position)| {
                            location = Some(position);
                            distance
                        }),
                        "minimum_tool_hole" if via => vias.get(identity).and_then(|via| via.tool),
                        "minimum_annular_ring" if via => vias.get(identity).and_then(|via| via.ring),
                        "maximum_via_aspect_ratio" if via => vias.get(identity).and_then(|via| via.aspect),
                        _ => continue,
                    };
                    applicable = true;
                    report.limit(check(vec![identity],location),measured,&limit,maximum,unit,if maximum {0.0} else {shape.guard})?;
                }
            }
            if !applicable
            {
                let (status, message) = if key == "minimum_clearance"
                    { (Status::Passed, "근접 후보 밖의 다른 net 쌍은 AABB 하한으로 제외했습니다.") }
                    else { (Status::NotApplicable, "해당 규칙을 적용할 객체가 없습니다.") };
                report.add(status, Check::new(key,message,vec![],vec![path]).sources(limit["source_refs"].clone())
                    .details(json!({"profile_id":profile["id"],"version":profile["version"],"label":label})))?;
            }
        }
        if !unknown.is_empty()
        {
            let mut unresolved = unknown.to_vec();
            unresolved.sort_unstable();
            report.add(Status::NotEvaluated, Check::new("manufacturing_coverage",
                "치수 미정/미지원 도체가 있어 전체 제조 규칙 합격을 확정하지 않습니다.", unresolved,
                vec![format!("manufacturing_profiles.{}",id(profile))]))?;
        }
    }
    if profiles.is_empty()
    {
        report.add(Status::NotEvaluated, Check::new("manufacturing_profile","검사에 적용할 제조 규칙이 지정되지 않았습니다.",
            vec![],vec!["manufacturing_profiles".into()]))?;
    }
    Ok(())
}

/// @brief 관통 시작과 끝 사이의 층 및 풋프린트 배치 외곽에 명시된 금지 규칙을 적용한다.
pub(super) fn keepouts(document: &Value, shapes: &[Footprint<'_>], report: &mut Report<'_>) -> Result<()>
{
    let orders: BTreeMap<_,_> = rows(&document["stackup"]).iter().filter(|layer| layer["role"] == "conductor")
        .filter_map(|layer| layer["order"].as_i64().map(|order| (id(layer),order))).collect();
    for hole in rows(&document["pcb"]["holes"])
    {
        if hole["plating"]["state"] != "unplated"
        {
            report.add(Status::NotEvaluated, Check::new("mechanical_plated_connectivity",
                "새 도금 홀/슬롯의 수직 접합은 전용 native 검수와 별도 평가가 필요합니다.",
                vec![id(hole)],vec!["pcb.holes".into()]))?;
        }
    }
    let mut budget = 200000;
    for row in rows(&document["pcb"]["keepouts"])
    {
        let all_layers = row["all_conductor_layers"] == true;
        let selected: BTreeSet<_> = if all_layers {orders.values().copied().collect()} else {
            rows(&row["layer_ids"]).iter().filter_map(|layer| orders.get(layer.as_str()?).copied()).collect()
        };
        if let Err(error) = check_keepout(document,row,shapes,&orders,&selected,all_layers,&mut budget,report)
        {
            let message = error.to_string();
            report.add(Status::NotEvaluated, Check::new("pcb_keepout",error_message(&message),
                vec![id(row)],vec!["pcb.keepouts".into()]))?;
        }
    }
    Ok(())
}

fn check_keepout(document: &Value, row: &Value, shapes: &[Footprint<'_>], orders: &BTreeMap<&str,i64>,
    selected: &BTreeSet<i64>, all_layers: bool, budget: &mut usize, report: &mut Report<'_>) -> Result<()>
{
    let guard = Footprint::from_pcb_feature(document,row,&row["shape"])?;
    let mut placements = Vec::new();
    if row["prohibit"]["footprints"] == true
    {
        for owner in rows(&document["pcb"]["footprints"])
        {
            let envelope = &owner["placement_envelope"];
            if envelope.is_null()
            {
                report.add(Status::NotEvaluated, Check::new("footprint_keepout",
                    "풋프린트 배치 외곽이 미정입니다. 패드 크기로 추정하지 않습니다.",vec![id(row),id(owner)],
                    vec!["pcb.footprints.placement_envelope".into()]))?;
                continue;
            }
            placements.push(Footprint::from_pcb_feature(document,owner,envelope)?);
        }
    }
    let candidates = shapes.iter().filter(|shape| {
        let source = shape.source;
        let role = match source["kind"].as_str()
        {
            Some("line_path" | "arc_path") => "tracks",
            Some("pad") => "pads",
            Some("via") => "vias",
            Some("planar_region") => "copper_pours",
            _ => return false,
        };
        let start = source["layer_id"].as_str().and_then(|id| orders.get(id));
        start.is_some_and(|start| {
            let stop = source["end_layer_id"].as_str().and_then(|id| orders.get(id)).unwrap_or(start);
            row["prohibit"][role] == true && start <= stop && selected.range(start..=stop).next().is_some()
        })
    }).chain(&placements);
    for candidate in candidates
    {
        let distance = guard.separation(candidate,budget).inspect_err(|error| {
            if matches!(error, Error::Resource(_))
            {
                *budget = 0;
            }
        })?;
        let (status,message) = if distance.distance == 0.0
        {
            (Status::Failed,"금지 영역을 침범했습니다.")
        }
        else
        {
            let status = if distance.distance <= guard.guard.max(candidate.guard) { Status::NotEvaluated } else { Status::Passed };
            (status,"명시 금지 영역과 실제 제거 후 경계를 비교했습니다.")
        };
        let scope = if all_layers {"all_conductors"} else {"selected_layers"};
        report.add(status, Check::new("pcb_keepout",message,vec![id(row),id(candidate.source)],
            vec![format!("pcb.keepouts.{}",id(row))]).measured(distance.distance).limit_value(0.0)
            .location(Some(distance.left)).details(json!({"scope":scope})))?;
    }
    Ok(())
}
