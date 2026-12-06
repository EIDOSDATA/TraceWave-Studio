//! @brief 실제 네이티브 해석 사례의 격자, 체적 및 급전 입력을 공개 검토 화면으로 옮긴다.

use super::{NativeCase, RAW_LIMIT, Region, boundary::{Boundary, PML_CELLS},
    plans::MAX_RUN_SECONDS};
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
const AXES: [&str; 3] = ["x","y","z"];
const VACUUM_SPEED_M_S: f64 = 299_792_458.0;

/// @brief 준비에 봉인한 계산 격자의 해시와 여섯 면을 데스크톱에 제공한다.
pub(crate) fn sealed_pcb_grid(plan: &Value) -> Result<Value>
{
    let case: NativeCase = serde_json::from_value(plan["case"]["native"].clone())?;
    let lines = grid_lines(&case.mesh_mm);
    Ok(json!({"lines_sha256":canonical_hash(&lines)?,"faces":case.boundaries(),
        "grid_line_counts":case.mesh_mm.each_ref().map(Vec::len)}))
}

fn grid_lines(mesh: &[Vec<f64>;3]) -> Value
{
    Value::Object(AXES.into_iter().zip(mesh).map(|(axis,values)| (axis.to_owned(),json!(values))).collect())
}

pub(crate) fn preview_pcb(plan: &Value, include_radiation_recording: bool) -> Result<Value>
{
    let document = &plan["source_semantics"];
    let sealed = &plan["case"];
    let settings = &sealed["public_settings"];
    let projection = &sealed["projection"];
    let case: NativeCase = serde_json::from_value(sealed["native"].clone())?;
    let fields = case.resolve_fields()?;
    let radiation = case.resolve_radiation()?;
    let bounds: [[f64;2];3] = serde_json::from_value(projection["auto_mesh"]["physical_board_bounds_mm"].clone())?;
    let model = included_model(document,&case,projection)?;
    let mesh = mesh_review(&case,sealed,bounds,settings,&model)?;
    let points = case.mesh_mm.iter().map(Vec::len).product::<usize>();
    let memory = 128 * 1024 * 1024 + points * 160;
    let [resource,cost] = costs(&case,points,memory,fields.as_ref(),radiation.as_ref());
    let mut result = json!({"revision_id":document["revision_id"],"settings":settings,"estimated":resource,
        "execution_estimate":cost,"omissions":[],"outputs":[],"mesh":mesh,"model":model});
    if let Some(rules) = projection["auto_mesh"].get("local_mesh")
    {
        result["mesh"]["local_mesh_report"] = rules.clone();
    }
    if case.ports.len() > 1
    {
        let ports: Vec<_> = case.ports.iter().enumerate().map(|(index,port)| {
            json!({"number":index+1,"id":port.id,"name":port.name,"reference_plane":port.reference_plane,
                "resistance_ohm":port.resistance_ohm})
        }).collect();
        result["multiport"] = json!(ports);
    }
    if let Some(fields) = fields
    {
        result["field_recording"] = fields.report();
    }
    if include_radiation_recording
    {
        if let Some(radiation) = radiation
        {
            result["radiation_recording"] = radiation.report();
        }
    }
    if canonical_bytes(&result)?.len() > 512 * 1024
    {
        return Err(Error::Resource("네이티브 해석 미리보기의 크기가 512 KiB를 초과했습니다."));
    }
    Ok(result)
}

fn costs(case: &NativeCase, points: usize, memory: usize, fields: Option<&super::field::Recording>,
    radiation: Option<&super::radiation::Recording<'_>>) -> [Value; 2]
{
    let ports = case.ports.len();
    let steps = case.timesteps as usize;
    let work = points * steps * ports;
    let mut bytes = 64 * 1024 + 8 * steps + 24 * case.mesh_mm.iter().map(Vec::len).sum::<usize>();
    if let Some(recording) = fields
    {
        let field = recording.report();
        bytes += 64 * 1024 + 24 * field["point_count"].as_u64().unwrap_or_default() as usize;
        if field["magnetic"].is_object()
        {
            bytes += 64 * 1024 + 24 * field["magnetic"]["point_count"].as_u64().unwrap_or_default() as usize;
        }
    }
    if let Some(recording) = radiation
    {
        let surface = recording.report();
        let counts: Vec<_> = case.mesh_mm.iter().enumerate().map(|(axis, lines)| {
            let lo = surface["start_mm"][axis].as_f64().unwrap_or(f64::NEG_INFINITY);
            let hi = surface["stop_mm"][axis].as_f64().unwrap_or(f64::INFINITY);
            lines.partition_point(|&value| value <= hi) - lines.partition_point(|&value| value < lo)
        }).collect();
        let area = counts[0]*counts[1] + counts[1]*counts[2] + counts[0]*counts[2];
        bytes += 12 * 16 * 1024 + 96 * area * surface["frequency_hz"].as_array().map_or(0,Vec::len);
    }
    let package_limit = Value::Null;
    [json!({"kind":"initial_estimate_not_measured","estimated_grid_points":points,"estimated_memory_bytes":memory,
        "max_wall_time_seconds":MAX_RUN_SECONDS,"max_output_bytes":package_limit,"max_artifact_bytes":RAW_LIMIT}),
     json!({"schema":"rfad.pcb-execution-cost/0.1","time_basis":"reference_throughput_at_max_timesteps",
        "wall_seconds_low":work as f64 / 25_500_000.0,"wall_seconds_high":work as f64 / 8_500_000.0,
        "memory_bytes":memory,"raw_output_bytes":bytes*ports*ports,"max_timesteps":steps,"num_threads":2,
        "plan_wall_limit_seconds":MAX_RUN_SECONDS,"package_limit_bytes":package_limit})]
}

fn mesh_review(case: &NativeCase, sealed: &Value, bounds: [[f64;2];3], public: &Value, model: &Value) -> Result<Value>
{
    let report = &sealed["projection"]["auto_mesh"];
    let boundary = case.boundaries();
    let mut axes = Map::new();
    let mut intervals = Vec::new();
    let mut reciprocal_squared = 0.0;
    for (index,axis) in AXES.into_iter().enumerate()
    {
        let values = &case.mesh_mm[index];
        let modes = [boundary[index*2],boundary[index*2+1]];
        let pml = modes.map(|mode| if mode == Boundary::Pml8 { PML_CELLS } else { 0 });
        let inner = [values[pml[0]], values[values.len()-1-pml[1]]];
        let steps = values.windows(2).enumerate().map(|(index, pair)| (index,pair[1]-pair[0]));
        let (start,minimum) = steps.clone().min_by(|left,right| left.1.total_cmp(&right.1))
            .ok_or(Error::Integrity("미리 볼 실제 격자선이 부족합니다."))?;
        let maximum = steps.map(|(_,width)| width).fold(0.0,f64::max);
        reciprocal_squared += minimum.recip().powi(2);
        intervals.push(interval("minimum_cell",index,[values[start],values[start+1]],values,"settings.grid_mm"));
        axes.insert(axis.to_owned(),json!({"pml_inner_mm":inner,"air_before_pml_mm":[bounds[index][0]-inner[0],inner[1]-bounds[index][1]],
            "min_cell_mm":minimum,"max_cell_mm":maximum,"boundary_modes":modes,"pml_cells":pml}));
    }
    for port in &case.ports
    {
        let index = port.axis;
        intervals.push(interval("feed_gap",index,[port.start_mm[index],port.stop_mm[index]],
            &case.mesh_mm[index],"settings.feature_subdivisions"));
    }
    let frequency = report["max_excitation_hz"].as_f64().ok_or(Error::Integrity("격자 여기 주파수 기록이 없습니다."))?;
    let count = intervals.len();
    let dt = 1e-3 / (VACUUM_SPEED_M_S*reciprocal_squared.sqrt());
    let lines = grid_lines(&case.mesh_mm);
    let clearance = super::preview_clearance::report(&model["included"], &case.mesh_mm, public["grid_mm"].as_f64().unwrap_or_default())?;
    Ok(json!({"lines_mm":lines,"model_bounds_mm":bounds,"axes":axes,"quality_reference":{"max_excitation_hz":frequency,
        "max_epsilon_r":report["max_epsilon_r"],"vacuum_wavelength_mm":VACUUM_SPEED_M_S / frequency * 1000.0,
        "model_wavelength_mm":report["model_wavelength_mm"],"min_wavelength_cells":10,"model_bounds_mm":bounds},
        "interval_report":{"intervals":intervals,"interval_total":count,"vacuum_cartesian_cfl_seconds":dt},
        "planar_clearances":clearance,"case_sha256":canonical_hash(sealed)?,"lines_sha256":canonical_hash(&lines)?}))
}

fn interval(kind: &str, axis: usize, [start,stop]: [f64;2], lines: &[f64], setting: &str) -> Value
{
    let (low,high) = (start.min(stop),start.max(stop));
    let first = lines.partition_point(|&line| line <= low).saturating_sub(1);
    let last = lines.partition_point(|&line| line < high);
    let full = lines.partition_point(|&line| line <= high).saturating_sub(lines.partition_point(|&line| line < low)+1);
    json!({"kind":kind,"axis":AXES[axis],"bounds_mm":[low,high],"width_mm":high-low,"first_line":first,
        "cells":last-first,"full_cells":full,"setting_path":setting})
}

fn included_model(document: &Value, case: &NativeCase, projection: &Value) -> Result<Value>
{
    let geometry = document["geometry"].as_array().map(Vec::as_slice).unwrap_or_default();
    let names = crate::project::native_geometry_labels(geometry)?;
    let sources = projection["property_sources"].as_array().ok_or(Error::Integrity("해석에 사용한 형상 원본 ID가 없습니다."))?;
    let layers: BTreeMap<_,_> = document["stackup"].as_array().into_iter().flatten()
        .filter_map(|layer| Some((layer["id"].as_str()?,layer["name"].as_str()?))).collect();
    let mut dielectric = Vec::new();
    let mut conductors = Vec::new();
    for (index,property) in case.properties.iter().enumerate()
    {
        let source = sources.get(index).filter(|source| source["property_index"] == index)
            .ok_or(Error::Integrity("공개 장면의 해석 속성과 원본 위치가 다릅니다."))?;
        let (destination,identity,label,role,primitives) = match property
        {
            Region::Dielectric {start_mm,stop_mm,..} =>
            {
                let id = source["layer_id"].as_str().unwrap_or_default();
                (&mut dielectric,id,layers.get(id).copied(),"dielectric",vec![box_primitive(start_mm,stop_mm)])
            }
            _ =>
            {
                let id = source["geometry_id"].as_str().unwrap_or_default();
                (&mut conductors,id,names.get(id).map(String::as_str),"conductor",conductor_primitives(property))
            }
        };
        let label = label.ok_or(Error::Integrity("해석 형상 또는 적층의 원래 표시 이름이 없습니다."))?;
        destination.push(json!({"id":identity,"name":label,"role":role,
            "native_property": format!("{role}_{identity}"),"primitives":primitives}));
    }
    dielectric.extend(conductors);
    dielectric.extend(case.ports.iter().enumerate().map(|(index,port)| json!({"id":port.id,"name":port.name,"role":"port",
        "native_property":format!("LumpedPort {}",index+1),
        "primitives":[{"kind":"segment","start_mm":port.start_mm,"stop_mm":port.stop_mm}]})));
    let excluded: Vec<_> = projection["omitted_geometry_ids"].as_array().into_iter().flatten().map(|id| {
        let key = id.as_str().unwrap_or_default();
        json!({"id":id,"name":names.get(key).map(String::as_str).unwrap_or(key),"reason":"include_in_em=false"})
    }).collect();
    Ok(json!({"included":dielectric,"excluded":excluded}))
}

fn conductor_primitives(region: &Region) -> Vec<Value>
{
    let polygon = |points: &[[f64;2]], z: f64| json!({"kind":"polygon","points_mm":points,"z_mm":[z,z]});
    match region
    {
        Region::Pec {start_mm,stop_mm} => vec![box_primitive(start_mm,stop_mm)],
        Region::PecPolygon {vertices_mm,z_mm} => vec![polygon(vertices_mm,*z_mm)],
        Region::PecPolygonSet {polygons_mm,z_mm} | Region::ConductingSheet {polygons_mm,z_mm,..} =>
            polygons_mm.iter().map(|points| polygon(points,*z_mm)).collect(),
        Region::Dielectric {..} => Vec::new(),
    }
}

fn box_primitive(start: &[f64;3], stop: &[f64;3]) -> Value
{
    json!({"kind":"box","bounds_mm":std::array::from_fn::<_,3,_>(|axis| [start[axis],stop[axis]])})
}
