//! @brief 같은 급전에서 기록한 E/H의 Yee 성분을 보간하여 면 전력 스펙트럼을 적분한다.

mod mesh;

use super::{AXES, Complex, FieldSamples, axis_index};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

type Bounds = [[f64; 2]; 3];

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Surface
{
    Rectangle {bounds_mm: Bounds, axis: char, direction: i8},
    Box {bounds_mm: Bounds},
    Mesh {vertices_mm: Vec<[f64; 3]>, triangles: Vec<[usize; 3]>},
}

struct Component<'a>
{
    axes: [&'a [f64]; 3],
    values: &'a [Complex],
    shape: [usize; 3],
}

#[derive(Default)]
struct Sum
{
    total: f64,
    correction: f64,
}

impl Sum
{
    fn add(&mut self, term: f64)
    {
        let next = self.total + term;
        self.correction += if self.total.abs() >= term.abs()
        {
            (self.total - next) + term
        }
        else
        {
            (term - next) + self.total
        };
        self.total = next;
    }

    fn value(&self) -> f64
    {
        self.total + self.correction
    }
}

impl FieldSamples
{
    /// @brief 설명 조회에서 세 축에 걸쳐 공통으로 보간할 수 있는 영역을 알린다.
    pub(crate) fn shared_flux_bounds(&self, magnetic: &Self) -> Option<Bounds>
    {
        if self.frequency_hz != magnetic.frequency_hz || self.shape.iter().chain(&magnetic.shape).any(|length| *length < 2)
        {
            return None;
        }
        let [ex,ey,ez] = self.volume_components();
        let [hx,hy,hz] = magnetic.volume_components();
        common_bounds(&[ex,ey,ez,hx,hy,hz]).ok()
    }

    /// @brief 세 축에서 E/H가 함께 기록된 표본만 사용하며 원문 좌표와 시간 위상을 유지한다.
    pub(crate) fn integrate_flux(&self, magnetic: &Self, frequency_index: usize, surface: &Value) -> Result<Value>
    {
        if self.monitor.magnetic() || !magnetic.monitor.magnetic() || self.frequency_hz != magnetic.frequency_hz
        {
            return Err(Error::Integrity("같은 여기와 주파수에서 기록한 E와 H가 필요합니다."));
        }
        if self.shape.iter().chain(&magnetic.shape).any(|length| *length < 2)
        {
            return Err(Error::Unsupported("지정 영역에 E와 H의 삼차원 체적 기록이 모두 필요합니다."));
        }
        if frequency_index != 0
        {
            return Err(Error::Schema("기록 주파수 인덱스가 유효하지 않습니다."));
        }
        if self.data.iter().chain(&magnetic.data).flatten().any(|value| !value.is_finite())
        {
            return Err(Error::Integrity("기록 체적에 유한하지 않은 복소 표본이 있습니다."));
        }
        let [ex,ey,ez] = self.volume_components();
        let [hx,hy,hz] = magnetic.volume_components();
        let components = [ex,ey,ez,hx,hy,hz];
        let common = common_bounds(&components)?;
        let mut report = match serde_json::from_value(surface.clone())?
        {
            Surface::Rectangle {bounds_mm, axis, direction} =>
            {
                let axis = axis_index(axis)?;
                if ![-1,1].contains(&direction)
                {
                    return Err(Error::Schema("직사각면의 법선 부호는 -1 또는 1이어야 합니다."));
                }
                validate_bounds(&bounds_mm, &common, Some(axis))?;
                rectangle_report(surface, &common, [face(&components, bounds_mm, axis, direction)?])
            }
            Surface::Box {bounds_mm} =>
            {
                validate_bounds(&bounds_mm, &common, None)?;
                let mut faces = Vec::with_capacity(6);
                for (axis,[lo,hi]) in bounds_mm.into_iter().enumerate()
                {
                    for (position, direction) in [(lo,-1),(hi,1)]
                    {
                        let mut bounds = bounds_mm;
                        bounds[axis] = [position;2];
                        faces.push(face(&components, bounds, axis, direction)?);
                    }
                }
                rectangle_report(surface, &common, faces)
            }
            Surface::Mesh {vertices_mm, triangles} => mesh::integrate(surface, &common, &components, &vertices_mm, &triangles)?,
        };
        report["profile"] = json!("rfad.pcb-field-flux/0.1");
        report["frequency_hz"] = json!(self.frequency_hz);
        report["electric_ref"] = self.source.clone();
        report["magnetic_ref"] = magnetic.source.clone();
        report["fourier_convention"] = json!("exp(-j*2*pi*f*t)");
        report["phase_correction"] = json!("native_dual_sample_times");
        Ok(report)
    }

    fn volume_components(&self) -> [Component<'_>; 3]
    {
        let count: usize = self.shape.iter().product();
        std::array::from_fn(|component| Component {
            axes: std::array::from_fn(|axis| self.coordinates(axis,component)),
            values: &self.data[component * count..(component + 1) * count],
            shape: self.shape,
        })
    }
}

fn common_bounds(components: &[Component<'_>; 6]) -> Result<Bounds>
{
    let mut bounds = [[f64::NEG_INFINITY,f64::INFINITY];3];
    for component in components
    {
        for (range, axis) in bounds.iter_mut().zip(component.axes)
        {
            range[0] = range[0].max(axis[0]);
            range[1] = range[1].min(axis[axis.len() - 1]);
        }
    }
    if bounds.iter().any(|[lo,hi]| lo >= hi)
    {
        return Err(Error::Unsupported("여섯 Yee 성분에 공통인 기록 체적이 없습니다."));
    }
    Ok(bounds)
}

fn validate_bounds(bounds: &Bounds, common: &Bounds, normal: Option<usize>) -> Result<()>
{
    for (axis,([lo,hi],[minimum,maximum])) in bounds.iter().zip(common).enumerate()
    {
        if !lo.is_finite() || !hi.is_finite() || lo < minimum || hi > maximum
        {
            return Err(Error::Schema("요청한 면이 기록된 여섯 성분의 공통 체적을 벗어납니다."));
        }
        if if Some(axis) == normal {lo != hi} else {lo >= hi}
        {
            return Err(Error::Schema("면의 수직축은 한 위치이고 나머지 축은 증가 구간이어야 합니다."));
        }
    }
    Ok(())
}

fn rectangle_report(surface: &Value, common: &Bounds, faces: impl IntoIterator<Item = (Value, f64)>) -> Value
{
    let mut total = Sum::default();
    let faces: Vec<_> = faces.into_iter().map(|(face, flux)| {
        total.add(flux);
        face
    }).collect();
    json!({"surface":surface,"common_bounds_mm":common,"faces":faces,"total_flux_w_s2":total.value(),
        "unit":"W*s^2","quadrature":"piecewise_tensor_gauss_2x2"})
}

/// @brief 접선 성분 보간 매듭마다 분할한 직사각면에서 두 점 Gauss 규칙을 적용한다.
fn face(components: &[Component<'_>; 6], bounds: Bounds, normal: usize, direction: i8) -> Result<(Value, f64)>
{
    let u = (normal + 1) % 3;
    let v = (normal + 2) % 3;
    let tangential = [&components[u],&components[3 + v],&components[v],&components[3 + u]];
    let first = quadrature(u, bounds[u], &tangential);
    let second = quadrature(v, bounds[v], &tangential);
    let mut integral = Sum::default();
    for &(a,wa) in &first
    {
        for &(b,wb) in &second
        {
            let mut point = [bounds[normal][0];3];
            point[u] = a;
            point[v] = b;
            let [eu,hv,ev,hu] = tangential.map(|component| component.interpolate(point));
            integral.add((real_product(eu, hv) - real_product(ev, hu)) * wa * wb);
        }
    }
    let flux = integral.value() * f64::from(direction) * 0.5e-6;
    let area = (bounds[u][1] - bounds[u][0]) * (bounds[v][1] - bounds[v][0]) * 1e-6;
    if !flux.is_finite() || !area.is_finite()
    {
        return Err(Error::Resource("면 통과량 또는 면적이 유한 수치 범위를 넘었습니다."));
    }
    Ok((json!({"axis":AXES[normal],"direction":direction,"bounds_mm":bounds,"area_m2":area,
        "quadrature_points":first.len() * second.len(),"flux_w_s2":flux}), flux))
}

fn quadrature(axis: usize, [lo,hi]: [f64; 2], components: &[&Component<'_>; 4]) -> Vec<(f64, f64)>
{
    let mut knots: Vec<_> = components.iter().flat_map(|component| component.axes[axis].iter().copied())
        .filter(|value| lo < *value && *value < hi).chain([lo,hi]).collect();
    sort_knots(&mut knots);
    knots.windows(2).flat_map(|pair| {
        let half = (pair[1] - pair[0]) * 0.5;
        let middle = pair[0] + half;
        let offset = half / 3_f64.sqrt();
        [(middle - offset,half),(middle + offset,half)]
    }).collect()
}

fn sort_knots(knots: &mut Vec<f64>)
{
    knots.sort_by(f64::total_cmp);
    knots.dedup();
}

fn real_product(field: Complex, conjugated: Complex) -> f64
{
    field[0] * conjugated[0] + field[1] * conjugated[1]
}

impl Component<'_>
{
    /// @brief 비균일 격자의 셀을 찾아 여덟 꼭짓점의 복소 표본을 삼선형 보간한다.
    fn interpolate(&self, point: [f64; 3]) -> Complex
    {
        let pairs = std::array::from_fn::<_, 3, _>(|axis| {
            let grid = self.axes[axis];
            let lower = grid.partition_point(|value| *value <= point[axis]).saturating_sub(1).min(grid.len() - 2);
            let t = (point[axis] - grid[lower]) / (grid[lower + 1] - grid[lower]);
            [(lower,1. - t),(lower + 1,t)]
        });
        let mut value = [0.,0.];
        let [_,ny,nz] = self.shape;
        for (x,a) in pairs[0]
        {
            for (y,b) in pairs[1]
            {
                for (z,c) in pairs[2]
                {
                    let weight = a * b * c;
                    let sample = self.values[(x * ny + y) * nz + z];
                    value[0] += sample[0] * weight;
                    value[1] += sample[1] * weight;
                }
            }
        }
        value
    }
}
