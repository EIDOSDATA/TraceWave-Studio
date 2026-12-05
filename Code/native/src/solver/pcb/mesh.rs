//! @brief 저장 PCB의 물리 경계와 급전 위치를 보존하는 자동 직교 격자를 만든다.

use super::{Substrate, coordinates, items, length, quantity};
use super::super::{GRID_MAX_CELLS, GRID_MAX_LINES};
use super::super::contour::{MAX_VERTICES, TOLERANCE_MM, arc_bounds, rectangle};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

mod graded;
mod local;

const MIN_CELL_MM: f64 = 0.0001;
const MIN_AIR_CELLS: usize = 9;
const C_MM_S: f64 = 299_792_458_000.;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options
{
    grid_mm: f64,
    air_padding_mm: f64,
    #[serde(default = "one")]
    feature_subdivisions: usize,
    mesh_policy: Option<graded::Policy>,
    #[serde(default)]
    local_mesh: Vec<local::Rule>,
}

fn one() -> usize
{
    1
}

/** @brief 저장 기판·층·도체·급전의 기준선 사이를 지정한 최대 간격으로 분할한다. */
pub(super) fn generate(document: &Value, options: Options, size: [f64; 2], physical_z: [f64; 2],
    substrates: &[Substrate], gaussian_hz: [f64; 2]) -> Result<([Vec<f64>; 3], Value)>
{
    let max_epsilon = substrates.iter().map(|layer| layer.dielectric.epsilon_r).fold(1., f64::max);
    let highest_hz = gaussian_hz[0] + gaussian_hz[1];
    if gaussian_hz.into_iter().any(|frequency| !frequency.is_finite() || frequency <= 0.) || !highest_hz.is_finite()
    {
        return Err(Error::Unit("자동 격자의 Gaussian 여기 중심과 폭은 유한한 양수여야 합니다."));
    }
    let wavelength_mm = (C_MM_S / highest_hz) / max_epsilon.sqrt();
    if !(MIN_CELL_MM..=wavelength_mm / 10.).contains(&options.grid_mm) || options.feature_subdivisions == 0
        || !options.air_padding_mm.is_finite() || options.air_padding_mm <= 0.
    {
        return Err(Error::Geometry("자동 격자의 양수 여백과 파장당 10셀 이상의 간격을 확인하십시오."));
    }
    let mut critical = [vec![0., size[0]], vec![0., size[1]], substrates.iter().flat_map(|layer| layer.bounds_mm).collect()];
    for shape in items(&document["geometry"])?.iter().filter(|shape| shape["include_in_em"] != false)
    {
        geometry_lines(document, shape, &mut critical)?;
    }
    for port in items(&document["ports"])?
    {
        let start: [f64; 3] = coordinates(document, &port["excitation_box"]["start"])?;
        let stop: [f64; 3] = coordinates(document, &port["excitation_box"]["stop"])?;
        for axis in 0..3
        {
            critical[axis].extend([start[axis], stop[axis], (start[axis] + stop[axis]) * 0.5]);
        }
    }
    let physical = [[0., size[0]], [0., size[1]], physical_z];
    let rules = local::compile(document,&options.local_mesh,&mut critical,physical)?;
    let grading = options.mesh_policy.as_ref().map(|policy|
        policy.resolve(options.grid_mm, options.air_padding_mm, C_MM_S / highest_hz)).transpose()?;
    let mut mesh = [Vec::new(), Vec::new(), Vec::new()];
    for (axis, mut points) in critical.into_iter().enumerate()
    {
        let inner = points.iter().fold([points[0]; 2], |[lower, upper], &point| [lower.min(point), upper.max(point)]);
        let values = if let Some(grading) = &grading
        {
            grading.extend(axis_lines(points,&options,&rules[axis])?, physical[axis])?
        }
        else
        {
            let [low, high] = physical[axis];
            points.extend([low - options.air_padding_mm, high + options.air_padding_mm]);
            axis_lines(points,&options,&rules[axis])?
        };
        if values.iter().take_while(|value| **value < inner[0] - TOLERANCE_MM).count() < MIN_AIR_CELLS
            || values.iter().rev().take_while(|value| **value > inner[1] + TOLERANCE_MM).count() < MIN_AIR_CELLS
        {
            return Err(Error::Geometry("기판 모델의 양쪽에 적어도 9개 공기 격자 간격이 필요합니다."));
        }
        mesh[axis] = values;
    }
    if mesh.iter().map(|axis| axis.len() - 1).product::<usize>() > GRID_MAX_CELLS
    {
        return Err(Error::Resource("첫 네이티브 해석 격자 상한을 초과했습니다."));
    }
    let mut report = json!({"kind":"critical_lines","grid_mm":options.grid_mm,
        "air_padding_mm":options.air_padding_mm,"feature_subdivisions":options.feature_subdivisions,
        "model_wavelength_mm":wavelength_mm,"max_excitation_hz":highest_hz,"max_epsilon_r":max_epsilon,
        "physical_board_bounds_mm":physical});
    if let Some(grading) = grading
    {
        report["mesh_policy"] = grading.report();
    }
    if !options.local_mesh.is_empty()
    {
        report["local_mesh"] = local::review(&rules,&mesh);
    }
    Ok((mesh, report))
}

fn geometry_lines(document: &Value, shape: &Value, critical: &mut [Vec<f64>; 3]) -> Result<()>
{
    let mut add = |points: [[f64; 2]; 2], margin: f64| {
        for axis in 0..2
        {
            critical[axis].extend([points[0][axis].min(points[1][axis]) - margin,
                points[0][axis].max(points[1][axis]) + margin]);
        }
    };
    match shape["kind"].as_str()
    {
        Some("pad") =>
        {
            let center = coordinates(document, &shape["center"])?;
            let size: [f64; 2] = coordinates(document, &shape["size"])?;
            if shape["pad_shape"] == "circle"
            {
                add([center, center], size[0] * 0.5);
            }
            else
            {
                let angle = quantity(document, &shape["rotation"], "angle")?;
                add(bounds(&rectangle(center, size, angle)), 0.);
            }
            critical[0].push(center[0]);
            critical[1].push(center[1]);
        }
        Some("line_path") =>
        {
            add([coordinates(document, &shape["start"])?, coordinates(document, &shape["end"])?],
                length(document, &shape["width"])? * 0.5);
        }
        Some("arc_path") =>
        {
            let center = coordinates(document, &shape["center"])?;
            let radius = length(document, &shape["radius"])?;
            let start = quantity(document, &shape["start_angle"], "angle")?;
            let sweep = quantity(document, &shape["sweep_angle"], "angle")?;
            add(arc_bounds(center, radius, start, sweep), length(document, &shape["width"])? * 0.5);
        }
        Some("planar_region") =>
        {
            let loops = std::iter::once(&shape["outer"]).chain(items(&shape["holes"])?);
            let mut count = 0;
            for vertices in loops
            {
                let vertices = items(vertices)?;
                count += vertices.len();
                if count > MAX_VERTICES
                {
                    return Err(Error::Resource("도체 외곽과 구멍은 합계 512개의 꼭짓점을 지원합니다."));
                }
                if vertices.len() < 3
                {
                    return Err(Error::Geometry("도체 외곽에 꼭짓점 세 개 이상이 필요합니다."));
                }
                let points = vertices.iter().map(|point| coordinates(document, point)).collect::<Result<Vec<_>>>()?;
                let [low, high] = bounds(&points);
                for axis in 0..2
                {
                    critical[axis].extend(points.iter().map(|point| point[axis]));
                    critical[axis].push((low[axis] + high[axis]) * 0.5);
                }
            }
        }
        _ => return Err(Error::Unsupported("원형 끝단의 선·원호, 패드와 평면 도체를 지원합니다.")),
    }
    Ok(())
}

fn bounds(points: &[[f64; 2]]) -> [[f64; 2]; 2]
{
    let mut extent = [points[0]; 2];
    for point in points
    {
        for (axis, coordinate) in point.iter().enumerate()
        {
            extent[0][axis] = extent[0][axis].min(*coordinate);
            extent[1][axis] = extent[1][axis].max(*coordinate);
        }
    }
    extent
}

/** @brief 비정상적으로 작은 간격과 자원 초과를 할당 전에 거절한다. */
fn axis_lines(mut points: Vec<f64>, options: &Options, rules: &[local::Interval]) -> Result<Vec<f64>>
{
    if points.iter().any(|point| !point.is_finite() || point.abs() > 1e6)
    {
        return Err(Error::Geometry("자동 격자에 유효한 물리 좌표가 필요합니다."));
    }
    points.sort_unstable_by(f64::total_cmp);
    let mut lines = Vec::new();
    for pair in points.windows(2)
    {
        let width = pair[1] - pair[0];
        if width <= TOLERANCE_MM
        {
            continue;
        }
        let maximum = local::width(rules,pair[0],pair[1]).map_or(options.grid_mm,|width| width.min(options.grid_mm));
        let count = ((width / maximum).ceil() as usize).max(options.feature_subdivisions);
        if count >= GRID_MAX_LINES - lines.len()
        {
            return Err(Error::Resource("자동 격자의 축별 격자선 상한을 초과했습니다."));
        }
        if width / (count as f64) < MIN_CELL_MM
        {
            return Err(Error::Geometry("자동 격자의 최소 격자 간격은 0.0001 mm입니다."));
        }
        lines.extend((0..count).map(|index| round_mm(pair[0] + width * index as f64 / count as f64)));
    }
    lines.push(round_mm(points[points.len() - 1]));
    Ok(lines)
}

fn round_mm(value: f64) -> f64
{
    (value * 1e12).round_ties_even() / 1e12
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 겹치는 국부 규칙은 우선순위와 같은 경우의 작은 폭으로 결정한다.
    #[test]
    fn local_rules_keep_anchors_and_priorities()
    {
        let mut anchors = std::array::from_fn(|_| vec![0.,1.,2.]);
        let options: Options = serde_json::from_value(json!({"grid_mm":0.5,"air_padding_mm":8.,"local_mesh":[
            {"kind":"gap","name":"좁은 원본","bounds_mm":[[0.5,1.5],[0,2],[0,2]],"priority":10,"max_cell_mm":{"x":0.1}},
            {"kind":"gap","name":"우선 적용","bounds_mm":[[0.75,1.25],[0,2],[0,2]],"priority":20,"max_cell_mm":{"x":0.25}},
            {"kind":"gap","name":"동률의 작은 폭","bounds_mm":[[1,1.25],[0,2],[0,2]],"priority":20,"max_cell_mm":{"x":0.125}}
        ]})).unwrap();
        let rules = local::compile(&json!({}),&options.local_mesh,&mut anchors,[[0.,2.];3]).unwrap();
        let lines = axis_lines(anchors[0].clone(),&options,&rules[0]).unwrap();
        assert!(lines.contains(&0.75) && lines.contains(&1.125));
        assert!(!lines.contains(&0.875));
        assert!(rules[1].is_empty() && rules[2].is_empty());
    }

    #[test]
    fn critical_intervals_keep_interfaces_and_bound_allocation()
    {
        let mut options = Options {grid_mm:0.6, air_padding_mm:8., feature_subdivisions:1, mesh_policy:None,local_mesh:Vec::new()};
        let lines = axis_lines(vec![2.5, 0.5, 0., 1.5, 0.5], &options,&[]).unwrap();
        assert_eq!(lines, [0., 0.5, 1., 1.5, 2., 2.5]);
        assert!(matches!(axis_lines(vec![0., 0.00001, 1.], &options,&[]), Err(Error::Geometry(_))));
        options.feature_subdivisions = usize::MAX;
        assert!(matches!(axis_lines(vec![0., 1.], &options,&[]), Err(Error::Resource(_))));
    }
}
