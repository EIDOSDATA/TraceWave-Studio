//! @brief 저장된 직사각 PCB의 적층·PEC 도체와 두 수직 급전을 CSXCAD 입력으로 투영한다.

use super::{NativeCase, Port, Region};
use crate::inspection::length_mm;
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(super) const SETTINGS_SCHEMA: &str = "tracewave.openems-pcb/0.1";
const TOLERANCE_MM: f64 = 1e-9;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings
{
    schema: String,
    name: String,
    conductor_model: String,
    mesh_mm: [Vec<f64>; 3],
    frequency_hz: Vec<f64>,
    gaussian_hz: [f64; 2],
    timesteps: u32,
    end_criterion: f64,
}

struct Electrode
{
    start_mm: [f64; 3],
    stop_mm: [f64; 3],
    net: Uuid,
}

impl Electrode
{
    fn contains(&self, point: [f64; 3]) -> bool
    {
        point.iter().enumerate().all(|(axis, value)| {
            *value >= self.start_mm[axis] - TOLERANCE_MM && *value <= self.stop_mm[axis] + TOLERANCE_MM
        })
    }

    fn overlaps(&self, other: &Self) -> bool
    {
        (0..3).all(|axis| self.start_mm[axis] <= other.stop_mm[axis] + TOLERANCE_MM
            && other.start_mm[axis] <= self.stop_mm[axis] + TOLERANCE_MM)
    }
}

pub(super) fn project(document: &Value, input: Value) -> Result<(NativeCase, Value)>
{
    let settings: Settings = serde_json::from_value(input)?;
    if settings.schema != SETTINGS_SCHEMA || settings.conductor_model != "pec"
    {
        return Err(Error::Unsupported("저장 PCB의 네이티브 입력에는 명시한 PEC 도체 모델이 필요합니다."));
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
    let [lower, substrate, upper] = items(&document["stackup"])? else
    {
        return Err(Error::Unsupported("하부 도체·유전체·상부 도체의 세 층이 필요합니다."));
    };
    let low = length(document, &substrate["z_min"])?;
    let high = low + length(document, &substrate["thickness"])?;
    let bottom_z = length(document, &lower["z_min"])?;
    let bottom_height = length(document, &lower["thickness"])?;
    let top_z = length(document, &upper["z_min"])?;
    let top_height = length(document, &upper["thickness"])?;
    if lower["role"] != "conductor" || substrate["role"] != "dielectric" || upper["role"] != "conductor"
        || low >= high || bottom_height <= 0.0 || top_height <= 0.0
        || !near(bottom_z + bottom_height, low) || !near(top_z, high)
    {
        return Err(Error::Geometry("도체가 유전체의 두 평면에 각각 접해야 합니다."));
    }
    let band = [
        *settings.frequency_hz.first().ok_or(Error::Unit("해석 주파수가 필요합니다."))?,
        *settings.frequency_hz.last().ok_or(Error::Unit("해석 주파수가 필요합니다."))?,
    ];
    let material_id = uuid(&substrate["material_id"])?;
    let material = items(&document["materials"])?.iter().find(|row| row["id"] == json!(material_id))
        .ok_or(Error::Schema("적층에 연결된 유전체 재료가 필요합니다."))?;
    check_band(document, material, band)?;
    if material["model"] != "isotropic_constant"
        || quantity(document, &material["tan_delta"], "dimensionless")? != 0.0
    {
        return Err(Error::Unsupported("손실 탄젠트 0과 별도 전도도의 등방성 상수 유전체를 지원합니다."));
    }
    let epsilon_r = quantity(document, &material["epsilon_r"], "dimensionless")?;
    let conductivity_s_m = quantity(document, &material["conductivity"], "conductivity")?;
    if !(1.0..=100.0).contains(&epsilon_r) || conductivity_s_m < 0.0
    {
        return Err(Error::Unit("유전체 상대 유전율 또는 전도도가 지원 범위를 벗어났습니다."));
    }
    let mut properties = Vec::new();
    let mut electrodes: BTreeMap<Uuid, Electrode> = BTreeMap::new();
    let mut mapping = Vec::new();
    let mut omitted = Vec::new();
    let geometry = items(&document["geometry"])?;
    if geometry.len() > 64
    {
        return Err(Error::Resource("저장 PCB 해석은 도체 원본을 최대 64개 지원합니다."));
    }
    for geometry in geometry
    {
        let geometry_id = uuid(&geometry["id"])?;
        if geometry["include_in_em"] == false
        {
            omitted.push(geometry_id);
            continue;
        }
        if geometry["include_in_em"] != true || geometry["kind"] != "pad" || geometry["pad_shape"] != "rectangle"
            || geometry["frame_id"] != frame["id"]
            || !matches!(geometry["role"].as_str(), Some("conductor" | "ground" | "feed" | "radiator" | "short"))
        {
            return Err(Error::Unsupported("저장 PCB에는 기판 좌표계의 사각형 도체 패드를 지원합니다."));
        }
        let z = if geometry["layer_id"] == lower["id"]
        {
            low
        }
        else if geometry["layer_id"] == upper["id"]
        {
            high
        }
        else
        {
            return Err(Error::Geometry("도체 패드에 외측 적층을 지정해야 합니다."));
        };
        let center: [f64; 2] = coordinates(document, &geometry["center"])?;
        let mut extent: [f64; 2] = coordinates(document, &geometry["size"])?;
        let turns = quantity(document, &geometry["rotation"], "angle")? / std::f64::consts::FRAC_PI_2;
        if (turns - turns.round()).abs() > 1e-9 || extent.iter().any(|length| *length <= 0.0)
        {
            return Err(Error::Geometry("격자축과 평행한 양의 도체 치수가 필요합니다."));
        }
        if turns.round().rem_euclid(2.0) == 1.0
        {
            extent.swap(0, 1);
        }
        let start = [center[0] - extent[0] * 0.5, center[1] - extent[1] * 0.5, z];
        let stop = [center[0] + extent[0] * 0.5, center[1] + extent[1] * 0.5, z];
        if (0..2).any(|axis| start[axis] < -TOLERANCE_MM || stop[axis] > size[axis] + TOLERANCE_MM)
        {
            return Err(Error::Geometry("도체 패드가 기판 경계를 벗어났습니다."));
        }
        let start_mm = snap(&settings.mesh_mm, start)?;
        let stop_mm = snap(&settings.mesh_mm, stop)?;
        if (0..2).any(|axis| start_mm[axis] >= stop_mm[axis])
        {
            return Err(Error::Geometry("도체 패드의 폭과 길이마다 하나 이상의 격자 셀이 필요합니다."));
        }
        let net = uuid(&geometry["net_id"])?;
        let electrode = Electrode {start_mm, stop_mm, net};
        if electrodes.values().any(|other| net != other.net && electrode.overlaps(other))
        {
            return Err(Error::Geometry("격자에 투영한 도체에서 서로 다른 네트가 접촉합니다."));
        }
        if !items(&document["nets"])?.iter().any(|row| row["id"] == json!(net))
            || electrodes.insert(geometry_id, electrode).is_some()
        {
            return Err(Error::Geometry("도체 패드의 ID와 네트 참조가 유효해야 합니다."));
        }
        mapping.push(json!({"property_index":properties.len(),"geometry_id":geometry_id,"layer_id":geometry["layer_id"]}));
        properties.push(Region::Pec { start_mm, stop_mm });
    }
    mapping.push(json!({"property_index":properties.len(),"board_id":board["id"],
        "layer_id":substrate["id"],"material_id":material_id}));
    properties.push(Region::Dielectric {
        start_mm:snap(&settings.mesh_mm, [0.,0.,low])?, stop_mm:snap(&settings.mesh_mm, [size[0],size[1],high])?,
        epsilon_r, conductivity_s_m,
    });
    let [first, second] = items(&document["ports"])? else
    {
        return Err(Error::Unsupported("저장 PCB에는 수직 집중 포트 두 개가 필요합니다."));
    };
    let a = make_port(document, first, &settings, band, [low, high], &electrodes)?;
    let b = make_port(document, second, &settings, band, [low, high], &electrodes)?;
    if a.start_mm == b.start_mm
    {
        return Err(Error::Geometry("두 포트의 급전 위치가 겹쳤습니다."));
    }
    let mapping = json!({"schema":"tracewave.openems-pcb-projection/0.1","conductor_model":"pec",
        "property_sources":mapping,"ports":[port_source(first),port_source(second)],"omitted_geometry_ids":omitted});
    Ok((NativeCase {
        schema:"tracewave.openems-two-port/0.1".to_owned(), name:settings.name, mesh_mm:settings.mesh_mm,
        properties, ports:[a,b], frequency_hz:settings.frequency_hz, gaussian_hz:settings.gaussian_hz,
        timesteps:settings.timesteps, end_criterion:settings.end_criterion,
    }, mapping))
}

fn make_port(document: &Value, source: &Value, settings: &Settings, band: [f64; 2], heights: [f64; 2],
    electrodes: &BTreeMap<Uuid, Electrode>) -> Result<Port>
{
    let direction: [f64; 3] = serde_json::from_value(source["direction"].clone())?;
    if source["kind"] != "lumped" || direction != [0.,0.,1.] || source["polarity"] != 1
    {
        return Err(Error::Unsupported("하부 기준 도체에서 상부 도체로 향하는 수직 집중 포트가 필요합니다."));
    }
    let start_mm = snap(&settings.mesh_mm, coordinates(document, &source["excitation_box"]["start"])?)?;
    let stop_mm = snap(&settings.mesh_mm, coordinates(document, &source["excitation_box"]["stop"])?)?;
    let reference = uuid(&source["reference_geometry_id"])?;
    let positive = uuid(&source["positive_geometry_id"])?;
    let connected = |id, point| -> Result<&Electrode> {
        electrodes.get(&id).filter(|electrode| electrode.contains(point))
            .ok_or(Error::Geometry("급전 끝점이 선언한 도체 패드에 닿아야 합니다."))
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
        aligned[axis] = *lines.iter().find(|value| near(**value, point[axis]))
            .ok_or(Error::Geometry("모든 기판 경계와 급전 끝점이 지정한 격자에 있어야 합니다."))?;
    }
    Ok(aligned)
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
