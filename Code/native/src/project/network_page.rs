//! @brief 불변 RF 복소 표에서 채널별 표본, 위상, 지연 및 품질 표시를 계산한다.

use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

mod compare;
mod delay;
mod export;
mod smith;
mod target;
pub(super) use target::{frequencies as assessment_frequencies, linear_targets};
pub use compare::{ComparisonPoint, ComplexComparison};
pub(super) use export::NETWORK_EXPORT_LIMIT;
pub(super) use export::{Hdf5Array, hdf5_profile};

type Pair = [f64; 2];
type Matrix<T> = Vec<Vec<T>>;

#[derive(Deserialize)]
pub(super) struct NetworkPage
{
    parameter_kind: String,
    unit: String,
    frequency_hz: Vec<f64>,
    port_ids: Vec<Uuid>,
    values_ri: Vec<Matrix<Option<Pair>>>,
    valid_mask: Vec<Matrix<bool>>,
    sample_status: Vec<Matrix<String>>,
    z0_ohm: Option<Vec<Vec<Option<Pair>>>>,
    wave_definition: String,
    phasor_convention: String,
    port_modes: Vec<String>,
    current_orientation: Vec<String>,
    sample_origin: Vec<String>,
}

impl NetworkPage
{
    pub(super) fn decode(dataset: &Value) -> Result<Self>
    {
        let table: Self = serde_json::from_value(dataset.clone())?;
        let ports = table.port_ids.len();
        let count = table.frequency_hz.len();
        if dataset["schema"] != "rfad.network-data/0.1"
            || !matches!((table.parameter_kind.as_str(), table.unit.as_str()), ("S", "1") | ("Z", "ohm") | ("Y", "S"))
            || !(1..=12).contains(&ports) || !(1..=1001).contains(&count)
            || table.port_ids.iter().collect::<BTreeSet<_>>().len() != ports
            || table.frequency_hz.iter().any(|value| !value.is_finite() || *value < 0.0)
            || table.frequency_hz.windows(2).any(|window| window[0] >= window[1])
            || !matrix_shape(&table.values_ri, count, ports) || !matrix_shape(&table.valid_mask, count, ports)
            || !matrix_shape(&table.sample_status, count, ports) || table.sample_origin.len() != count
            || table.port_modes.len() != ports || table.current_orientation.len() != ports
            || ["port_names", "reference_planes"].iter().any(|key| dataset[*key].as_array().is_none_or(|row| row.len() != ports))
            || table.z0_ohm.as_ref().is_some_and(|rows| rows.len() != count || rows.iter().any(|row| row.len() != ports))
        {
            return Err(Error::Integrity("복소 자료의 스키마, 단위, 포트와 주파수 축을 확인할 수 없습니다."));
        }
        let pairs = table.values_ri.iter().flatten().flatten();
        let flags = table.valid_mask.iter().flatten().flatten();
        let states = table.sample_status.iter().flatten().flatten();
        if pairs.zip(flags).zip(states).any(|((pair, valid), state)| {
            *valid != (state == "valid") || (*valid && pair.is_none())
                || !matches!(state.as_str(), "valid" | "missing" | "singular" | "ill_conditioned" | "unsupported" | "outside_validity" | "nonfinite")
        })
        {
            return Err(Error::Integrity("복소 자료의 표본 상태와 유효 마스크가 다릅니다."));
        }
        Ok(table)
    }

    pub(super) fn descriptor(&self, dataset: &Value) -> Value
    {
        let mut descriptor = json!({"sample_count":self.frequency_hz.len(),"frequency_min_hz":self.frequency_hz[0],
            "frequency_max_hz":self.frequency_hz.last(),"source_snapshot":dataset["provenance"]["snapshot"],
            "z0_ohm":self.z0_ohm.as_ref().map(|rows| &rows[0]),
            "z0_frequency_dependent":self.z0_ohm.as_ref().is_some_and(|rows| rows[1..].iter().any(|row| *row != rows[0])),
            "invalid_value_count":self.valid_mask.iter().flatten().flatten().filter(|valid| !**valid).count(),
            "sample_origins":self.sample_origin.iter().collect::<BTreeSet<_>>()});
        for key in ["schema", "parameter_kind", "unit", "port_ids", "port_names", "wave_definition", "phasor_convention",
            "reference_planes", "port_modes", "current_orientation", "conditions", "source_refs"]
        {
            descriptor[key] = dataset[key].clone();
        }
        descriptor
    }

    pub(super) fn page(&self, [row, column]: [usize; 2], offset: usize, limit: usize) -> Result<Value>
    {
        let count = self.frequency_hz.len();
        if row >= self.port_ids.len() || column >= self.port_ids.len() || offset >= count
        {
            return Err(Error::Schema("복소 행렬 채널 또는 시작 표본이 범위를 벗어났습니다."));
        }
        if !(1..=201).contains(&limit)
        {
            return Err(Error::Resource("복소 표본 한 페이지에 1~201개를 지정하십시오."));
        }
        let end = (offset + limit).min(count);
        let entries: Vec<_> = (offset..end).map(|index| self.sample(index, row, column)).collect();
        Ok(json!({"samples":entries,"offset":offset,"total":count,"next_offset":(end < count).then_some(end),
            "channel":{"row":row,"column":column},"parameter_kind":self.parameter_kind,"unit":self.unit}))
    }

    pub(super) fn marker(&self, [row, column]: [usize; 2], frequency_hz: f64) -> Result<Value>
    {
        if row >= self.port_ids.len() || column >= self.port_ids.len() || !frequency_hz.is_finite() || frequency_hz < 0.0
        {
            return Err(Error::Schema("마커의 주파수 또는 포트 조합이 유효하지 않습니다."));
        }
        let index = self.frequency_hz.binary_search_by(|value| value.partial_cmp(&frequency_hz).expect("유한 주파수 비교")).ok();
        Ok(json!({"found":index.is_some(),"reason":index.is_none().then_some("frequency_missing"),
            "point":index.map(|index| self.sample(index, row, column))}))
    }

    fn sample(&self, index: usize, row: usize, column: usize) -> Value
    {
        let pair = self.value(index, row, column);
        let magnitude = pair.map(pair_magnitude);
        let phase = pair.and_then(phase);
        let (decibel, db_state) = match (self.is_s(), magnitude)
        {
            (false, _) => (None, "not_applicable"),
            (_, None) => (None, "missing"),
            (_, Some(0.0)) => (None, "negative_infinity"),
            (_, Some(magnitude)) => finite_state(20.0 * magnitude.log10(), "finite"),
        };
        let (vswr, vswr_state) = match (self.is_s() && row == column, magnitude)
        {
            (false, _) => (None, "not_applicable"),
            (_, None) => (None, "missing"),
            (_, Some(1.0)) => (None, "positive_infinity"),
            (_, Some(magnitude)) if magnitude > 1.0 => (None, "undefined_active"),
            (_, Some(magnitude)) => finite_state((1.0 + magnitude) / (1.0 - magnitude), "finite"),
        };
        let phase_state = match (pair, phase)
        {
            (None, _) => "missing",
            (_, None) => "undefined_zero_magnitude",
            (_, Some(_)) => "finite",
        };
        let (delay, delay_state) = self.group_delay(index, row, column);
        let (sigma, sigma_state, residual, residual_state) = self.quality(index);
        json!({"index":index,"frequency_hz":self.frequency_hz[index],"z0_ohm":self.z0_ohm.as_ref().map(|rows| &rows[index]),
            "real":pair.map(|point| point[0]),"imag":pair.map(|point| point[1]),"magnitude":magnitude.filter(|value| value.is_finite()),
            "magnitude_db":decibel,"magnitude_db_state":db_state,"phase_deg":phase.map(f64::to_degrees),"phase_state":phase_state,
            "vswr":vswr,"vswr_state":vswr_state,"group_delay_ns":delay,"group_delay_ns_state":delay_state,
            "sigma_max":sigma,"sigma_max_state":sigma_state,"reciprocity_residual":residual,"reciprocity_residual_state":residual_state,
            "status":self.sample_status[index][row][column],"valid":pair.is_some(),"origin":self.sample_origin[index],
            "zero_magnitude":magnitude == Some(0.0)})
    }

    pub(super) fn is_s(&self) -> bool
    {
        self.parameter_kind == "S"
    }

    fn value(&self, index: usize, row: usize, column: usize) -> Option<Pair>
    {
        if self.valid_mask[index][row][column]
        {
            return self.values_ri[index][row][column];
        }
        None
    }

    fn quality(&self, index: usize) -> (Option<f64>, &'static str, Option<f64>, &'static str)
    {
        let ports = self.port_ids.len();
        let unavailable = |reason| (None, reason, None, if ports > 1 {reason} else {"not_applicable"});
        if !self.is_s()
        {
            return unavailable("not_applicable");
        }
        if !self.z0_ohm.as_ref().is_some_and(|rows| {
            let terminations = &rows[index];
            terminations[0].is_some_and(|[real, imag]| real > 0.0 && imag == 0.0)
                && terminations.iter().all(|value| *value == terminations[0])
        }) || !matches!(self.wave_definition.as_str(), "power" | "traveling")
            || self.port_modes.iter().any(|mode| mode != "single_ended") || self.current_orientation.iter().any(|way| way != "into_dut")
        {
            return unavailable("quality_basis_unknown");
        }
        if self.valid_mask[index].iter().flatten().any(|valid| !valid)
        {
            return unavailable("matrix_incomplete");
        }
        let matrix = &self.values_ri[index];
        let scale = matrix.iter().flatten().flatten().flatten().fold(0.0_f64, |largest, value| largest.max(value.abs()));
        let (sigma, residual) = if scale > 0.0
        {
            let scaled: Matrix<Pair> = matrix.iter().map(|row| row.iter().map(|value| {
                value.expect("마스크에서 유효한 복소수").map(|component| component / scale)
            }).collect()).collect();
            let mut residual = 0.0_f64;
            for (row, values) in scaled.iter().enumerate()
            {
                for (column, [real, imag]) in values.iter().copied().enumerate().take(row)
                {
                    let transpose = scaled[column][row];
                    residual = residual.max((real - transpose[0]).hypot(imag - transpose[1]));
                }
            }
            (scale * singular_max(&scaled), scale * residual)
        }
        else
        {
            (0.0, 0.0)
        };
        let (sigma, sigma_state) = finite_state(sigma, if sigma > 1.0 + 1e-12 {"over_unity"} else {"finite"});
        let (residual, residual_state) = if ports > 1
        {
            finite_state(residual, if residual > 1e-12 {"nonzero_residual"} else {"finite"})
        }
        else
        {
            (None, "not_applicable")
        };
        (sigma, sigma_state, residual, residual_state)
    }
}

fn phase([real, imag]: Pair) -> Option<f64>
{
    (real != 0.0 || imag != 0.0).then(|| imag.atan2(real))
}

fn finite_state(value: f64, state: &'static str) -> (Option<f64>, &'static str)
{
    if value.is_finite()
    {
        return (Some(value), state);
    }
    (None, "nonfinite")
}

fn matrix_shape<T>(rows: &[Matrix<T>], frequencies: usize, ports: usize) -> bool
{
    rows.len() == frequencies && rows.iter().all(|matrix| matrix.len() == ports && matrix.iter().all(|row| row.len() == ports))
}

fn gram(matrix: &[Vec<Pair>], column: usize, other: usize) -> Pair
{
    matrix.iter().fold([0.0, 0.0], |[real, imaginary], row| {
        let [a, b] = row[column];
        let [c, d] = row[other];
        [real + a * c + b * d, imaginary + a * d - b * c]
    })
}

/// @brief 단위원 근처에서 제곱과 합의 잔차를 보정해 VSWR의 경계 상태를 구분한다.
fn pair_magnitude([real, imag]: Pair) -> f64
{
    let estimate = real.hypot(imag);
    if (estimate - 1.0).abs() > 4.0 * f64::EPSILON
    {
        return estimate;
    }
    let [large, small] = if real.abs() >= imag.abs() {[real, imag]} else {[imag, real]};
    let a = large * large;
    let b = small * small;
    let sum = a + b;
    let low = ((a - sum) + b) + large.mul_add(large, -a) + small.mul_add(small, -b);
    let root = sum.sqrt();
    root + ((-root).mul_add(root, sum) + low) / (2.0 * root)
}

/// @brief 에르미트 행렬 SᴴS의 최대 고윳값으로 가장 큰 특이값을 구한다.
pub(super) fn singular_max(matrix: &[Vec<Pair>]) -> f64
{
    let count = matrix.len();
    let left = gram(matrix, 0, 0)[0];
    if count == 1
    {
        return left.sqrt();
    }
    if count == 2
    {
        let right = gram(matrix, 1, 1)[0];
        let [real, imag] = gram(matrix, 0, 1);
        return ((left + right + (left - right).hypot(2.0 * real.hypot(imag))) / 2.0).sqrt();
    }
    let size = count * 2;
    let mut real_symmetric = vec![vec![0.0; size]; size];
    for row in 0..count
    {
        for column in 0..count
        {
            let [real, imag] = gram(matrix, row, column);
            real_symmetric[row][column] = real;
            real_symmetric[row + count][column + count] = real;
            real_symmetric[row][column + count] = -imag;
            real_symmetric[row + count][column] = imag;
        }
    }
    jacobi_max(&mut real_symmetric).sqrt()
}

/// @brief 실대칭 표현에 순환 야코비 회전을 적용해 최대 고윳값을 구한다.
fn jacobi_max(matrix: &mut [Vec<f64>]) -> f64
{
    let size = matrix.len();
    for _ in 0..24
    {
        let mut changed = false;
        for first in 0..size
        {
            for second in first + 1..size
            {
                let cross = matrix[first][second];
                if cross.abs() <= 2e-15
                {
                    continue;
                }
                changed = true;
                let difference = (matrix[second][second] - matrix[first][first]) / (2.0 * cross);
                let ratio = difference.signum() / (difference.abs() + difference.hypot(1.0));
                let cosine = 1.0 / ratio.hypot(1.0);
                let sine = ratio * cosine;
                matrix[first][first] -= ratio * cross;
                matrix[second][second] += ratio * cross;
                matrix[first][second] = 0.0;
                matrix[second][first] = 0.0;
                for index in (0..size).filter(|index| *index != first && *index != second)
                {
                    let prior_first = matrix[index][first];
                    let prior_second = matrix[index][second];
                    let rotated_first = cosine * prior_first - sine * prior_second;
                    let rotated_second = sine * prior_first + cosine * prior_second;
                    matrix[index][first] = rotated_first;
                    matrix[first][index] = rotated_first;
                    matrix[index][second] = rotated_second;
                    matrix[second][index] = rotated_second;
                }
            }
        }
        if !changed
        {
            break;
        }
    }
    matrix.iter().enumerate().fold(0.0_f64, |largest, (index, row)| largest.max(row[index]))
}

#[cfg(test)]
mod markers;

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn unit_circle_keeps_the_rounded_magnitude_and_neighbors_distinct()
    {
        assert_eq!(pair_magnitude([0.992546151641322, 0.12186934340514748]), 1.0);
        assert_eq!(pair_magnitude([1.0_f64.next_down(), 0.0]), 1.0_f64.next_down());
        assert_eq!(pair_magnitude([1.0_f64.next_up(), 0.0]), 1.0_f64.next_up());
    }

    #[test]
    fn complex_rank_one_has_the_same_singular_value_on_every_supported_port_count()
    {
        let arguments = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        for count in 1..=12
        {
            let matrix: Matrix<Pair> = (0..count).map(|row| {
                (0..count).map(|column| arguments[(row + column) % arguments.len()]).collect()
            }).collect();
            assert!((singular_max(&matrix) - count as f64).abs() < 1e-12);
        }
    }
}
