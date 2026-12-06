//! @brief 저장 PCB의 적층·평면 도체와 수직 급전을 CSXCAD 입력으로 투영한다.

use super::{NativeCase, Port, Region, SINGLE_PORT_SCHEMA, TWO_PORT_SCHEMA};
use super::boundary::{Boundary, check_clearance};
use super::field;
use super::radiation;
use super::contour::{Contour, MAX_VERTICES, TOLERANCE_MM, closed_ring, open_arc, perforated_region, rectangle, rounded};
use crate::inspection::length_mm;
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

mod mesh;
mod yee;

pub(super) const SETTINGS_SCHEMA: &str = "tracewave.openems-pcb/0.1";
const EPSILON_0_F_M: f64 = 8.854_187_812_8e-12;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings
{
    schema: String,
    name: String,
    conductor_model: String,
    mesh_mm: Option<[Vec<f64>; 3]>,
    auto_mesh: Option<mesh::Options>,
    frequency_hz: Vec<f64>,
    gaussian_hz: [f64; 2],
    timesteps: u32,
    end_criterion: f64,
    boundary_conditions: Option<[Boundary; 6]>,
    field_probe: Option<field::Request>,
    radiation: Option<radiation::Request>,
    #[serde(default = "default_curve_tolerance")]
    curve_tolerance_mm: f64,
}

fn default_curve_tolerance() -> f64
{
    0.025
}

struct Electrode
{
    contours: Vec<Contour>,
    z_mm: f64,
    net: Uuid,
    sheet: Option<SheetMaterial>,
}

#[derive(PartialEq)]
struct SheetMaterial
{
    id: Uuid,
    conductivity_s_m: f64,
    thickness_m: f64,
}

struct Dielectric
{
    epsilon_r: f64,
    kappa_s_m: f64,
    loss: Option<Value>,
}

struct Substrate
{
    layer_id: Uuid,
    material_id: Uuid,
    bounds_mm: [f64; 2],
    dielectric: Dielectric,
}

impl Electrode
{
    fn contains(&self, point: [f64; 3]) -> bool
    {
        near(point[2], self.z_mm) && self.contours.iter().any(|contour| contour.contains([point[0], point[1]]))
    }

    fn overlaps(&self, other: &Self) -> bool
    {
        near(self.z_mm, other.z_mm) && self.contours.iter().any(|contour| other.contours.iter().any(|other| contour.touches(other)))
    }

    fn sheet_conflict(&self, other: &Self, clearance: f64) -> bool
    {
        (self.z_mm - other.z_mm).abs() <= 1e-8 && (self.net != other.net || self.sheet != other.sheet)
            && self.contours.iter().any(|contour| other.contours.iter().any(|other| contour.within_gap(other, clearance)))
    }
}

pub(super) fn project(document: &Value, input: Value, audit_sheet: bool) -> Result<(NativeCase, Value)>
{
    let settings: Settings = serde_json::from_value(input)?;
    if settings.schema != SETTINGS_SCHEMA || !matches!(settings.conductor_model.as_str(), "pec" | "conducting_sheet")
    {
        return Err(Error::Unsupported("저장 PCB의 네이티브 입력에는 PEC 또는 유한 전도도 시트 모델이 필요합니다."));
    }
    if !(0.001..=0.25).contains(&settings.curve_tolerance_mm)
    {
        return Err(Error::Unit("도체 곡선 근사 오차는 0.001~0.25 mm여야 합니다."));
    }
    let board = &document["board"];
    let outline = &board["outline"];
    let frame = &document["frames"]["board"];
    let rotation: [[f64; 3]; 3] = serde_json::from_value(frame["rotation"].clone())?;
    let translation: [f64; 3] = serde_json::from_value(frame["translation_si"].clone())?;
    if outline["kind"] != "rectangle" || frame["id"] != board["frame_id"]
        || rotation != [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]] || translation != [0.,0.,0.]
        || board.get("cutouts").is_some_and(|cuts| cuts.as_array().is_none_or(|items| !items.is_empty()))
        || document.get("pcb").is_some() || document["extensions"].get("rfad.physical_setup").is_some()
        || !items(&document["environment"])?.is_empty()
    {
        return Err(Error::Unsupported("항등 기판 좌표계의 절삭 없는 직사각 PCB를 지원합니다."));
    }
    let size = [length(document, &outline["width"])?, length(document, &outline["height"])?];
    if size.iter().any(|dimension| *dimension <= 0.0)
    {
        return Err(Error::Geometry("기판 폭과 높이는 양수여야 합니다."));
    }
    let [lower, substrates @ .., upper] = items(&document["stackup"])? else
    {
        return Err(Error::Unsupported("두 외측 도체와 한 층 이상의 유전체가 필요합니다."));
    };
    if lower["role"] != "conductor" || upper["role"] != "conductor"
        || !(1..=6).contains(&substrates.len()) || substrates.iter().any(|row| row["role"] != "dielectric")
    {
        return Err(Error::Unsupported("두 외측 도체 사이의 1~6개 유전체 층을 지원합니다."));
    }
    let band = [
        *settings.frequency_hz.first().ok_or(Error::Unit("해석 주파수가 필요합니다."))?,
        *settings.frequency_hz.last().ok_or(Error::Unit("해석 주파수가 필요합니다."))?,
    ];
    let substrates = substrates.iter().map(|layer| substrate(document, layer, band)).collect::<Result<Vec<_>>>()?;
    let [physical_bottom, bottom_contact] = layer_bounds(document, lower)?;
    let [top_contact, physical_top] = layer_bounds(document, upper)?;
    let contacts = substrates.first().zip(substrates.last()).filter(|(first, last)|
        near(first.bounds_mm[0], bottom_contact) && near(last.bounds_mm[1], top_contact));
    let Some((first, last)) = contacts else
    {
        return Err(Error::Geometry("두 외측 도체가 유전체 적층의 각 면에 접해야 합니다."));
    };
    let [low, high] = [first.bounds_mm[0], last.bounds_mm[1]];
    if substrates.windows(2).any(|pair| !near(pair[0].bounds_mm[1], pair[1].bounds_mm[0]))
    {
        return Err(Error::Geometry("이웃한 유전체 층이 적층 순서대로 접해야 합니다."));
    }
    let mut properties = Vec::new();
    let mut sheet_points = 0;
    let mut electrodes: BTreeMap<Uuid, Electrode> = BTreeMap::new();
    let mut mapping = Vec::new();
    let mut omitted = Vec::new();
    let geometry = items(&document["geometry"])?;
    if geometry.len() > 64
    {
        return Err(Error::Resource("저장 PCB 해석은 도체 원본을 최대 64개 지원합니다."));
    }
    let sources = items(&document["ports"])?;
    if !(1..=2).contains(&sources.len())
    {
        return Err(Error::Unsupported("저장 PCB에는 수직 집중 포트 한 개 또는 두 개가 필요합니다."));
    }
    let (mesh_mm, mesh_report) = match (settings.mesh_mm, settings.auto_mesh)
    {
        (Some(fixed), None) => (fixed, None),
        (None, Some(options)) =>
        {
            let (generated, report) = mesh::generate(document, options, size, [physical_bottom, physical_top],
                &substrates, settings.gaussian_hz)?;
            (generated, Some(report))
        }
        _ => return Err(Error::Schema("고정 mesh_mm 또는 auto_mesh 중 하나를 지정하십시오.")),
    };
    for geometry in geometry
    {
        let geometry_id = uuid(&geometry["id"])?;
        if geometry["include_in_em"] == false
        {
            omitted.push(geometry_id);
            continue;
        }
        if geometry["include_in_em"] != true || geometry["frame_id"] != frame["id"]
            || !matches!(geometry["role"].as_str(), Some("conductor" | "ground" | "feed" | "radiator" | "short"))
        {
            return Err(Error::Unsupported("저장 PCB의 기판 좌표계에 해석할 평면 도체를 지정하십시오."));
        }
        let (layer, z) = if geometry["layer_id"] == lower["id"]
        {
            (lower, low)
        }
        else if geometry["layer_id"] == upper["id"]
        {
            (upper, high)
        }
        else
        {
            return Err(Error::Geometry("도체에 외측 적층을 지정해야 합니다."));
        };
        let (contours, mut property) = metal_region(document, geometry, &mesh_mm, settings.curve_tolerance_mm, size, z)?;
        let net = uuid(&geometry["net_id"])?;
        let mut electrode = Electrode {contours, z_mm: snap_axis(&mesh_mm[2], z)?, net, sheet:None};
        if settings.conductor_model == "pec" && electrodes.values().any(|other| net != other.net && electrode.overlaps(other))
        {
            return Err(Error::Geometry("격자에 투영한 도체에서 서로 다른 네트가 접촉합니다."));
        }
        let mut source = json!({"property_index":properties.len(),"geometry_id":geometry_id,"layer_id":geometry["layer_id"]});
        if let Region::PecPolygon {vertices_mm, ..} = &property
        {
            source["primitive"] = json!("polygon");
            source["vertex_count"] = json!(vertices_mm.len());
            if matches!(geometry["kind"].as_str(), Some("line_path" | "arc_path")) || geometry["pad_shape"] == "circle"
            {
                source["curve_tolerance_mm"] = json!(settings.curve_tolerance_mm);
            }
        }
        if let Region::PecPolygonSet {polygons_mm, ..} = &property
        {
            source["primitive"] = json!("polygon_set");
            source["polygon_count"] = json!(polygons_mm.len());
            source["vertex_count"] = json!(polygons_mm.iter().map(Vec::len).sum::<usize>());
            if geometry["kind"] == "arc_path"
            {
                source["curve_tolerance_mm"] = json!(settings.curve_tolerance_mm);
            }
            if let Some(holes) = geometry["holes"].as_array()
            {
                source["hole_count"] = json!(holes.len());
            }
        }
        if settings.conductor_model == "conducting_sheet"
        {
            sheet_points += electrode.contours.iter().map(|contour| contour.vertices.len()).sum::<usize>();
            if sheet_points > super::contour::MAX_POLYGON_SET_VERTICES
            {
                return Err(Error::Resource("시트 접촉 검사의 전체 다각형 꼭짓점 수가 상한을 초과했습니다."));
            }
            property = conducting_sheet(document, geometry, layer, band, &mut electrode, &mut source)?;
            let clearance = 2. * settings.curve_tolerance_mm + 1e-7;
            if electrodes.values().any(|other| electrode.sheet_conflict(other, clearance))
            {
                return Err(Error::Connectivity("서로 다른 네트 또는 재료의 동박 시트가 접촉하거나 곡선 근사 오차 이내입니다."));
            }
        }
        if !items(&document["nets"])?.iter().any(|row| row["id"] == json!(net))
            || electrodes.insert(geometry_id, electrode).is_some()
        {
            return Err(Error::Geometry("도체의 ID와 네트 참조가 유효해야 합니다."));
        }
        mapping.push(source);
        properties.push(property);
    }
    for Substrate {layer_id, material_id, bounds_mm:[start, stop], dielectric} in substrates
    {
        let mut layer_source = json!({"property_index":properties.len(),"board_id":board["id"],
            "layer_id":layer_id,"material_id":material_id});
        if let Some(loss) = dielectric.loss
        {
            layer_source["dielectric_loss"] = loss;
        }
        mapping.push(layer_source);
        properties.push(Region::Dielectric {
            start_mm:snap(&mesh_mm, [0.,0.,start])?, stop_mm:snap(&mesh_mm, [size[0],size[1],stop])?,
            epsilon_r:dielectric.epsilon_r, conductivity_s_m:dielectric.kappa_s_m,
        });
    }
    let ports: Vec<_> = sources.iter().map(|source| make_port(document, source, &mesh_mm, band, [low, high], &electrodes))
        .collect::<Result<_>>()?;
    if let [first,second] = ports.as_slice()
        && first.start_mm == second.start_mm
    {
        return Err(Error::Geometry("두 포트의 급전 위치가 겹쳤습니다."));
    }
    if audit_sheet && settings.conductor_model == "conducting_sheet"
    {
        yee::check(&mesh_mm, &electrodes, sources.iter().zip(&ports))?;
    }
    let mut mapping = json!({"schema":"tracewave.openems-pcb-projection/0.1","conductor_model":settings.conductor_model,
        "property_sources":mapping,"ports":sources.iter().map(port_source).collect::<Vec<_>>(),"omitted_geometry_ids":omitted});
    if let Some(report) = mesh_report
    {
        mapping["auto_mesh"] = report;
    }
    let board_bounds = [[0.,size[0]], [0.,size[1]], [physical_bottom,physical_top]];
    if let Some(faces) = settings.boundary_conditions
    {
        let interfaces = check_clearance(&mesh_mm, faces, board_bounds)?;
        mapping["boundary_conditions"] = json!({"faces":faces,"pml_cells_per_face":faces.map(|face|
            if face == Boundary::Pml8 {super::boundary::PML_CELLS} else {0}),
            "pml_inner_boundary_mm":interfaces,"physical_board_bounds_mm":board_bounds});
    }
    let schema = if ports.len() == 1 {SINGLE_PORT_SCHEMA} else {TWO_PORT_SCHEMA};
    let case = NativeCase {
        schema:schema.to_owned(), name:settings.name, mesh_mm,
        properties, ports, frequency_hz:settings.frequency_hz, gaussian_hz:settings.gaussian_hz,
        timesteps:settings.timesteps, end_criterion:settings.end_criterion, boundary_conditions:settings.boundary_conditions,
        field_probe:settings.field_probe,
        radiation:settings.radiation.map(|request| radiation::Input {request, physical_board_bounds_mm:board_bounds}),
    };
    if let Some(recording) = case.resolve_fields()?
    {
        mapping["field_recording"] = recording.report();
    }
    if let Some(surface) = case.resolve_radiation()?
    {
        mapping["radiation_recording"] = surface.report();
    }
    Ok((case, mapping))
}

/// @brief 저장 적층의 실제 하단과 상단을 구한다.
fn layer_bounds(document: &Value, layer: &Value) -> Result<[f64; 2]>
{
    let low = length(document, &layer["z_min"])?;
    let high = low + length(document, &layer["thickness"])?;
    if !high.is_finite() || high <= low
    {
        return Err(Error::Geometry("적층 두께는 유한한 양수여야 합니다."));
    }
    Ok([low, high])
}

fn substrate(document: &Value, layer: &Value, band: [f64; 2]) -> Result<Substrate>
{
    let (material_id, material) = assigned_material(document, &layer["material_id"])?;
    Ok(Substrate {layer_id:uuid(&layer["id"])?, material_id, bounds_mm:layer_bounds(document, layer)?,
        dielectric:dielectric_model(document, material, band)?})
}

fn assigned_material<'a>(document: &'a Value, reference: &Value) -> Result<(Uuid, &'a Value)>
{
    let id = uuid(reference).map_err(|_| Error::MaterialUnknown("해석에 사용할 저장 재료를 지정하십시오."))?;
    let row = items(&document["materials"])?.iter().find(|row| row["id"] == json!(id))
        .ok_or(Error::MaterialUnknown("프로젝트 원본에 지정한 해석 재료가 필요합니다."))?;
    Ok((id, row))
}

/// @brief 도체의 재료 우선순위와 저장 층 두께를 유한 전도 시트에 고정한다.
fn conducting_sheet(document: &Value, geometry: &Value, layer: &Value, band: [f64; 2],
    electrode: &mut Electrode, source: &mut Value) -> Result<Region>
{
    let local = !geometry["material_ref"].is_null();
    let reference = if local {&geometry["material_ref"]} else {&layer["material_id"]};
    let (material_id, material) = assigned_material(document, reference)?;
    if material["model"] != "isotropic_constant"
    {
        return Err(Error::Unsupported("유한 전도도 시트에는 독립 전도도가 있는 등방성 상수 도체 재료가 필요합니다."));
    }
    check_material_band(document, material, band)?;
    let conductivity_s_m = material_value(document, &material["conductivity"], "conductivity")?;
    let thickness_m = length(document, &layer["thickness"])? * 0.001;
    let polygons_mm = electrode.contours.iter().map(|contour| contour.vertices.clone()).collect();
    electrode.sheet = Some(SheetMaterial {id:material_id, conductivity_s_m, thickness_m});
    let assignment = if local {"geometry_material_ref"} else {"layer_material_id"};
    source["conducting_sheet"] = json!({"material_id":material_id,"assignment":assignment,"conductivity_s_per_m":conductivity_s_m,
        "thickness_m":thickness_m,"sheet_z_mm":electrode.z_mm});
    Ok(Region::ConductingSheet {polygons_mm, z_mm:electrode.z_mm, conductivity_s_m, thickness_m})
}

/// @brief 해석 대역 중앙의 등가 상수 전도도를 저장 손실 모델에서 계산한다.
fn dielectric_model(document: &Value, material: &Value, band: [f64; 2]) -> Result<Dielectric>
{
    let model = material["model"].as_str();
    let independent = match model
    {
        Some("isotropic_constant") => true,
        Some("isotropic_constant_total_tan_delta") => false,
        _ => return Err(Error::Unsupported("저장 적층의 등방성 상수 유전체 손실 모델이 필요합니다.")),
    };
    check_material_band(document, material, band)?;
    let epsilon_r = material_value(document, &material["epsilon_r"], "dimensionless")?;
    let tan_delta = material_value(document, &material["tan_delta"], "dimensionless")?;
    let separate = independent.then(|| material_value(document, &material["conductivity"], "conductivity")).transpose()?;
    if !(1.0..=100.0).contains(&epsilon_r) || !(0.0..=1.0).contains(&tan_delta)
        || separate.is_some_and(|value| value < 0.)
    {
        return Err(Error::MaterialRange("유전체의 상대 유전율, 손실 탄젠트 또는 전도도가 허용 범위를 벗어났습니다."));
    }
    let frequency = (band[0] + band[1]) * 0.5;
    let from_tangent = std::f64::consts::TAU * frequency * EPSILON_0_F_M * epsilon_r * tan_delta;
    let kappa_s_m = if tan_delta == 0.
    {
        separate.unwrap_or_default()
    }
    else
    {
        separate.unwrap_or_default() + from_tangent
    };
    if !kappa_s_m.is_finite()
    {
        return Err(Error::MaterialRange("유전체 손실의 등가 전도도가 유한하지 않습니다."));
    }
    let loss = (tan_delta != 0. || !independent).then(|| json!({
        "model":model,"epsilon_r":epsilon_r,"tan_delta":tan_delta,
        "loss_reference_frequency_hz":frequency,"conductivity_s_per_m":separate,
        "tan_delta_kappa_s_per_m":from_tangent,"kappa_s_per_m":kappa_s_m,
        "loss_partition":if independent {"separate_conductivity_plus_tan_delta"} else {"total_electric_loss_from_tan_delta_no_separate_conductivity"},
        "loss_approximation":"constant_kappa_at_band_center",
    }));
    Ok(Dielectric {epsilon_r, kappa_s_m, loss})
}

fn check_material_band(document: &Value, material: &Value, band: [f64; 2]) -> Result<()>
{
    let range = &material["validity_hz"];
    let lower = quantity(document, &range["min"], "frequency")
        .map_err(|_| Error::MaterialRange("저장 재료의 유효 주파수 하한이 필요합니다."))?;
    let upper = quantity(document, &range["max"], "frequency")
        .map_err(|_| Error::MaterialRange("저장 재료의 유효 주파수 상한이 필요합니다."))?;
    if lower <= 0. || lower > band[0] || upper < band[1] || lower >= upper
    {
        return Err(Error::MaterialRange("저장 재료의 유효 대역이 모든 해석 주파수를 포함해야 합니다."));
    }
    Ok(())
}

fn material_value(document: &Value, value: &Value, dimension: &str) -> Result<f64>
{
    let resolved = value["parameter_id"].as_str().map_or(value, |id| &document["parameters"][id]["quantity"]);
    if resolved["value_si"].is_null()
    {
        return Err(Error::MaterialUnknown("저장 재료의 해석에 필요한 물성이 미정입니다."));
    }
    quantity(document, value, dimension)
}

/** @brief 원본 폭·끝단과 윤곽에 맞는 PEC 형상을 고정 좌표로 투영한다. */
fn metal_region(document: &Value, geometry: &Value, mesh: &[Vec<f64>; 3], curve_tolerance_mm: f64,
    size: [f64; 2], z: f64) -> Result<(Vec<Contour>, Region)>
{
    let mut box_coordinates = None;
    let vertices = match geometry["kind"].as_str()
    {
        Some("pad") =>
        {
            let center = coordinates(document, &geometry["center"])?;
            let mut sides: [f64; 2] = coordinates(document, &geometry["size"])?;
            let angle = quantity(document, &geometry["rotation"], "angle")?;
            if sides.iter().any(|length| *length <= 0.)
            {
                return Err(Error::Geometry("도체 패드의 두 치수는 양수여야 합니다."));
            }
            match geometry["pad_shape"].as_str()
            {
                Some("rectangle") =>
                {
                    let turns = angle / std::f64::consts::FRAC_PI_2;
                    if (turns - turns.round()).abs() <= 1e-9
                    {
                        if turns.round().rem_euclid(2.) == 1.
                        {
                            sides.swap(0, 1);
                        }
                        let start = std::array::from_fn(|axis| center[axis] - 0.5 * sides[axis]);
                        let stop = std::array::from_fn(|axis| center[axis] + 0.5 * sides[axis]);
                        box_coordinates = Some([start, stop]);
                        [start, [stop[0], start[1]], stop, [start[0], stop[1]]].to_vec()
                    }
                    else
                    {
                        rectangle(center, sides, angle)
                    }
                }
                Some("circle") if near(sides[0], sides[1]) =>
                {
                    let radius = sides[0] * 0.5;
                    check_round_bounds(center, center, radius, size)?;
                    rounded(center, None, radius, curve_tolerance_mm)?
                }
                _ => return Err(Error::Unsupported("도체 패드는 사각형 또는 두 축 지름이 같은 원입니다.")),
            }
        }
        Some("line_path") =>
        {
            let start = coordinates(document, &geometry["start"])?;
            let end = coordinates(document, &geometry["end"])?;
            let radius = length(document, &geometry["width"])? * 0.5;
            check_round_bounds(start, end, radius, size)?;
            rounded(start, Some(end), radius, curve_tolerance_mm)?
        }
        Some("arc_path") =>
        {
            let center = coordinates(document, &geometry["center"])?;
            let radius = length(document, &geometry["radius"])?;
            let width = length(document, &geometry["width"])?;
            let start = quantity(document, &geometry["start_angle"], "angle")?;
            let sweep = quantity(document, &geometry["sweep_angle"], "angle")?;
            if (sweep.abs() - std::f64::consts::TAU).abs() <= 1e-12
            {
                check_round_bounds(center, center, radius + width * 0.5, size)?;
                let facets = closed_ring(center, radius, width, start, sweep, curve_tolerance_mm, mesh)?;
                return polygon_set(facets, mesh, z);
            }
            let (vertices, [lower, upper]) = open_arc(center, radius, width, start, sweep, curve_tolerance_mm)?;
            check_round_bounds(lower, upper, width * 0.5, size)?;
            vertices
        }
        Some("planar_region") =>
        {
            let outer = items(&geometry["outer"])?;
            let holes = items(&geometry["holes"])?;
            let count = outer.len() + holes.iter().map(|hole| items(hole).map(<[Value]>::len)).sum::<Result<usize>>()?;
            if count > MAX_VERTICES
            {
                return Err(Error::Resource("도체 외곽과 구멍은 합계 512개의 꼭짓점을 지원합니다."));
            }
            let outer = outer.iter().map(|point| coordinates(document, point)).collect::<Result<Vec<_>>>()?;
            if !holes.is_empty()
            {
                let outer = Contour::new(outer)?;
                if !outer.inside_board(size)
                {
                    return Err(Error::Geometry("도체 외곽이 기판 경계를 벗어났습니다."));
                }
                let holes = holes.iter().map(|hole| {
                    Contour::new(items(hole)?.iter().map(|point| coordinates(document, point)).collect::<Result<_>>()?)
                }).collect::<Result<Vec<_>>>()?;
                return polygon_set(perforated_region(outer, holes, mesh)?, mesh, z);
            }
            outer
        }
        _ => return Err(Error::Unsupported("원형 끝단의 선·원호, 패드와 평면 도체를 지원합니다.")),
    };
    let contour = Contour::new(vertices)?;
    if !contour.inside_board(size)
    {
        return Err(Error::Geometry("도체 외곽이 기판 경계를 벗어났습니다."));
    }
    if let Some([[x1, y1], [x2, y2]]) = box_coordinates
    {
        let start_mm = snap(mesh, [x1, y1, z])?;
        let stop_mm = snap(mesh, [x2, y2, z])?;
        if (0..2).any(|axis| start_mm[axis] >= stop_mm[axis])
        {
            return Err(Error::Geometry("도체 패드의 폭과 길이마다 하나 이상의 격자 셀이 필요합니다."));
        }
        let [x1, y1, _] = start_mm;
        let [x2, y2, _] = stop_mm;
        let snapped = Contour::new(vec![[x1,y1],[x2,y1],[x2,y2],[x1,y2]])?;
        return Ok((vec![snapped], Region::Pec {start_mm, stop_mm}));
    }
    let z_mm = snap_axis(&mesh[2], z)?;
    if !contour.resolved_by(mesh)
    {
        return Err(Error::Geometry("도체 다각형을 지정한 고정 격자의 전기장 변으로 해상할 수 없습니다."));
    }
    let property = Region::PecPolygon {vertices_mm: contour.vertices.clone(), z_mm};
    Ok((vec![contour], property))
}

fn polygon_set(contours: Vec<Contour>, mesh: &[Vec<f64>; 3], z: f64) -> Result<(Vec<Contour>, Region)>
{
    if !contours.iter().any(|part| part.resolved_by(mesh))
    {
        return Err(Error::Geometry("도체 외곽을 고정 격자의 전기장 변으로 해상할 수 없습니다."));
    }
    let polygons_mm = contours.iter().map(|part| part.vertices.clone()).collect();
    Ok((contours, Region::PecPolygonSet {polygons_mm, z_mm: snap_axis(&mesh[2], z)?}))
}

fn check_round_bounds(start: [f64; 2], end: [f64; 2], radius: f64, size: [f64; 2]) -> Result<()>
{
    if (0..2).any(|axis| start[axis].min(end[axis]) - radius < -TOLERANCE_MM
        || start[axis].max(end[axis]) + radius > size[axis] + TOLERANCE_MM)
    {
        return Err(Error::Geometry("원형 도체 또는 직선 끝단이 기판 경계를 벗어났습니다."));
    }
    Ok(())
}

/// @brief PCB 설정의 현재 여기 지원 범위를 계획과 데스크톱 입력 검사에서 공유한다.
pub(crate) fn unsupported_pcb_excitation(source: &Value) -> Result<Vec<(&'static str, &'static str)>>
{
    let direction: [f64; 3] = serde_json::from_value(source["direction"].clone())?;
    let checks = [
        (source["kind"] == "lumped", "kind", "PCB 해석은 집중 포트를 지원합니다."),
        (direction == [0., 0., 1.], "direction", "PCB 해석의 여기 방향은 X 0, Y 0, Z +1이어야 합니다."),
        (source["polarity"] == 1, "polarity", "PCB 해석의 급전 극성은 +1이어야 합니다."),
    ];
    Ok(checks.into_iter().filter(|(supported, _, _)| !supported).map(|(_, field, message)| (field, message)).collect())
}

fn make_port(document: &Value, source: &Value, mesh: &[Vec<f64>; 3], band: [f64; 2], heights: [f64; 2],
    electrodes: &BTreeMap<Uuid, Electrode>) -> Result<Port>
{
    if !unsupported_pcb_excitation(source)?.is_empty()
    {
        return Err(Error::Unsupported("하부 기준 도체에서 상부 도체로 향하는 수직 집중 포트가 필요합니다."));
    }
    let start_mm = snap(mesh, coordinates(document, &source["excitation_box"]["start"])?)?;
    let stop_mm = snap(mesh, coordinates(document, &source["excitation_box"]["stop"])?)?;
    let reference = uuid(&source["reference_geometry_id"])?;
    let positive = uuid(&source["positive_geometry_id"])?;
    let connected = |id, point| -> Result<&Electrode> {
        electrodes.get(&id).filter(|electrode| electrode.contains(point))
            .ok_or(Error::Geometry("급전 끝점이 선언한 도체 영역에 닿아야 합니다."))
    };
    if start_mm[..2] != stop_mm[..2] || !near(start_mm[2], heights[0]) || !near(stop_mm[2], heights[1])
        || connected(reference, start_mm)?.net == connected(positive, stop_mm)?.net
    {
        return Err(Error::Geometry("두 외측 도체와 다른 네트를 잇는 수직 간극을 지정하십시오."));
    }
    check_band(document, source, band)?;
    Ok(Port {
        id:uuid(&source["id"])?, axis:2, start_mm, stop_mm,
        resistance_ohm:quantity(document, &source["resistance"], "impedance")?,
        name:text(&source["name"])?, reference_plane:text(&source["reference_plane"])?,
    })
}

fn port_source(port: &Value) -> Value
{
    json!({"id":port["id"],"reference_geometry_id":port["reference_geometry_id"],"positive_geometry_id":port["positive_geometry_id"]})
}

fn check_band(document: &Value, record: &Value, band: [f64; 2]) -> Result<()>
{
    let range = &record["validity_hz"];
    let low = quantity(document, &range["min"], "frequency")?;
    let high = quantity(document, &range["max"], "frequency")?;
    if low <= 0.0 || band[0] < low || band[1] > high
    {
        return Err(Error::Unit("재료와 급전의 유효 대역에 모든 해석 주파수가 있어야 합니다."));
    }
    Ok(())
}

fn quantity(document: &Value, value: &Value, dimension: &str) -> Result<f64>
{
    let quantity = value["parameter_id"].as_str().map_or(value, |id| &document["parameters"][id]["quantity"]);
    quantity["value_si"].as_f64().filter(|value| value.is_finite() && quantity["dimension"] == dimension)
        .ok_or(Error::Unit("저장 PCB의 해석에 차원이 맞는 유한한 수량이 필요합니다."))
}

fn length(document: &Value, value: &Value) -> Result<f64>
{
    length_mm(document, value)?.ok_or(Error::Unit("저장 PCB의 해석에 확정한 길이가 필요합니다."))
}

fn coordinates<const N: usize>(document: &Value, value: &Value) -> Result<[f64; N]>
{
    let items = items(value)?;
    if items.len() != N
    {
        return Err(Error::Geometry("좌표의 차원 수가 저장 PCB 계약과 다릅니다."));
    }
    let mut out = [0.; N];
    for (cell, item) in out.iter_mut().zip(items)
    {
        *cell = length(document, item)?;
    }
    Ok(out)
}

fn snap(mesh: &[Vec<f64>; 3], point: [f64; 3]) -> Result<[f64; 3]>
{
    let mut aligned = [0.; 3];
    for (axis, lines) in mesh.iter().enumerate()
    {
        aligned[axis] = snap_axis(lines, point[axis])?;
    }
    Ok(aligned)
}

fn snap_axis(lines: &[f64], coordinate: f64) -> Result<f64>
{
    lines.iter().copied().find(|value| near(*value, coordinate))
        .ok_or(Error::Geometry("기판 경계·도체 평면과 급전 끝점은 지정한 격자에 있어야 합니다."))
}

fn near(a: f64, b: f64) -> bool
{
    (a - b).abs() <= TOLERANCE_MM
}

fn items(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("저장 PCB의 계약에 목록 값이 필요합니다."))
}

fn uuid(value: &Value) -> Result<Uuid>
{
    Ok(serde_json::from_value(value.clone())?)
}

fn text(value: &Value) -> Result<String>
{
    value.as_str().filter(|value| !value.is_empty()).map(str::to_owned)
        .ok_or(Error::Schema("저장 PCB에 이름과 급전 기준면이 필요합니다."))
}
