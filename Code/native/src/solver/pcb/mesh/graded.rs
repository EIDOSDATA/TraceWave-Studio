//! @brief 내부 격자에서 일정한 PML 공기 격자로 이어지는 성장 제한 전이를 만든다.

use super::{GRID_MAX_LINES, MIN_CELL_MM, round_mm};
use crate::solver::boundary::PML_CELLS;
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Policy
{
    GradedAir {air_cell_mm: f64, growth_ratio: f64},
}

pub(super) struct Grading
{
    air_cell_mm: f64,
    growth_ratio: f64,
    padding_cells: usize,
}

impl Policy
{
    /// @brief 요청 간격과 진공 파장 및 외면 기준 정수 격자 조건을 확인한다.
    pub(super) fn resolve(&self, grid_mm: f64, padding: f64, vacuum_wavelength_mm: f64) -> Result<Grading>
    {
        let &Self::GradedAir {air_cell_mm, growth_ratio} = self;
        if !(grid_mm..=10.).contains(&air_cell_mm) || !(1.05..=1.5).contains(&growth_ratio)
            || air_cell_mm > vacuum_wavelength_mm / 10.
        {
            return Err(Error::Geometry("공기 간격은 모델 간격 이상 10 mm 및 진공 파장/10 이하이고, 성장률은 1.05~1.5여야 합니다."));
        }
        let ratio = padding / air_cell_mm;
        let cells = ratio.round();
        if (ratio - cells).abs() > 1e-10 || cells < 12.
        {
            return Err(Error::Geometry("공기 여백은 공기 격자 간격의 정수배이며 12배 이상이어야 합니다."));
        }
        if cells > GRID_MAX_LINES as f64
        {
            return Err(Error::Resource("공기 여백이 축별 격자선 상한을 초과했습니다."));
        }
        Ok(Grading {air_cell_mm, growth_ratio, padding_cells:cells as usize})
    }
}

impl Grading
{
    pub(super) fn report(&self) -> Value
    {
        json!({"kind":"graded_air","air_cell_mm":self.air_cell_mm,"growth_ratio":self.growth_ratio,
            "padding_cells":self.padding_cells,"minimum_constant_cells_per_end":PML_CELLS})
    }

    /// @brief 양쪽 실제 외면에서 시작한 공기 격자에 기존 내부선을 그대로 연결한다.
    pub(super) fn extend(&self, interior: Vec<f64>, physical: [f64; 2]) -> Result<Vec<f64>>
    {
        let len = interior.len();
        if len < 2
        {
            return Err(Error::Geometry("공기 전이에는 축마다 두 개 이상의 모델 격자선이 필요합니다."));
        }
        let lower = self.outside(interior[0], interior[1] - interior[0], physical[0], -1.)?;
        let upper = self.outside(interior[len - 1], interior[len - 1] - interior[len - 2], physical[1], 1.)?;
        if lower.len() + upper.len() + len > GRID_MAX_LINES
        {
            return Err(Error::Resource("공기 전이를 포함한 축별 격자선 상한을 초과했습니다."));
        }
        let values: Vec<_> = lower.into_iter().rev().chain(interior).chain(upper).collect();
        if values.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(Error::Geometry("공기 전이의 격자선이 엄격히 증가해야 합니다."));
        }
        Ok(values)
    }

    fn outside(&self, anchor: f64, adjacent: f64, physical: f64, sign: f64) -> Result<Vec<f64>>
    {
        let offset = (physical - anchor) * sign;
        if offset < -1e-9 || adjacent < MIN_CELL_MM
        {
            return Err(Error::Geometry("공기 전이의 기판 외면과 내부 격자 간격을 확인하십시오."));
        }
        let (coarse, steps) = transition(adjacent, offset.max(0.), self.air_cell_mm, self.growth_ratio)?;
        if self.padding_cells < coarse + PML_CELLS + 1
        {
            return Err(Error::Geometry("공기 전이 다음에 흡수층 8셀과 추가 공기 격자 한 개가 필요합니다."));
        }
        let mut points: Vec<_> = steps.iter().scan(0., |distance, step| {
            *distance += step;
            Some(round_mm(anchor + sign * *distance))
        }).collect();
        points[steps.len() - 1] = round_mm(physical + sign * coarse as f64 * self.air_cell_mm);
        points.extend((coarse + 1..=self.padding_cells).map(|index| round_mm(physical + sign * index as f64 * self.air_cell_mm)));
        let widths: Vec<_> = std::iter::once(anchor).chain(points.iter().copied()).zip(points.iter().copied())
            .map(|(left, right)| (right - left) * sign).collect();
        let ratios = std::iter::once(adjacent).chain(widths.iter().copied()).zip(widths.iter().copied());
        if widths.iter().any(|value| *value <= 0. || *value > self.air_cell_mm + 1e-9)
            || ratios.into_iter().any(|(a,b)| (a / b).max(b / a) > self.growth_ratio + 1e-8)
            || widths.iter().rev().take(PML_CELLS).any(|width| (*width - self.air_cell_mm).abs() > 1e-9)
        {
            return Err(Error::Geometry("공기 전이의 실제 성장률 또는 흡수층 격자 폭이 설정과 다릅니다."));
        }
        Ok(points)
    }
}

/** @brief 성장률 범위의 최소·최대 수열을 혼합해 공기 정수 격자까지 이어지는 전이를 결정한다. */
fn transition(adjacent: f64, offset: f64, air: f64, growth: f64) -> Result<(usize, Vec<f64>)>
{
    let powers: Vec<_> = (0..GRID_MAX_LINES).map(|exponent| growth.powi(exponent as i32)).collect();
    let mut best: Option<(usize, usize, Vec<f64>)> = None;
    for coarse in 1..=32
    {
        let distance = coarse as f64 * air + offset;
        for count in coarse..GRID_MAX_LINES
        {
            let extra = count - coarse;
            if best.as_ref().is_some_and(|(best_extra, ..)| extra >= *best_extra)
            {
                break;
            }
            if adjacent * powers[count] < air
            {
                continue;
            }
            let bounds: Vec<_> = (0..count).map(|i| {
                [(adjacent / growth).max(air / powers[count - 1 - i]), air.min(adjacent * powers[i + 1])]
            }).collect();
            if bounds.iter().any(|[lower, upper]| *lower > *upper + 1e-12)
            {
                continue;
            }
            let [lower, upper] = bounds.iter().fold([0.,0.], |[sum_low, sum_high], [lo, hi]| [sum_low + lo, sum_high + hi]);
            if lower > distance + 1e-12
            {
                break;
            }
            if upper < distance - 1e-12
            {
                continue;
            }
            let blend = if upper > lower {((distance - lower) / (upper - lower)).clamp(0., 1.)} else {0.};
            let steps = bounds.into_iter().map(|[lo, hi]| lo + blend * (hi - lo)).collect();
            best = Some((extra, coarse, steps));
            break;
        }
    }
    best.map(|(_, coarse, steps)| (coarse, steps))
        .ok_or(Error::Geometry("설정한 성장률과 접면 격자를 만족하는 유한 공기 전이가 없습니다."))
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn extending_padding_keeps_the_transition_and_constant_end_cells()
    {
        let rule = Policy::GradedAir {air_cell_mm:1.5, growth_ratio:1.3};
        let interior = vec![0.,0.5,1.];
        let physical = [-0.035,1.035];
        let first = rule.resolve(0.8, 24., 65.).unwrap().extend(interior.clone(), physical).unwrap();
        let extended = rule.resolve(0.8, 27., 65.).unwrap().extend(interior, physical).unwrap();
        assert_eq!(first, extended[2..extended.len() - 2]);
        assert!(first.windows(2).take(PML_CELLS).all(|pair| (pair[1] - pair[0] - 1.5).abs() <= 1e-9));
        assert!(first.windows(2).rev().take(PML_CELLS).all(|pair| (pair[1] - pair[0] - 1.5).abs() <= 1e-9));
    }
}
