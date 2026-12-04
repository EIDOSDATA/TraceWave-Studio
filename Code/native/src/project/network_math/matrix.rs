//! @brief 양의 실수 Z0에서 S/Z/Y 변환의 조건수와 독립 잔차를 검사한다.

use super::{CONDITION_LIMIT, MINIMUM_SINGULAR, RESIDUAL_LIMIT, Complex, add, divide, divide_real, magnitude, multiply_real, product, subtract};
use crate::project::network_page::singular_max;
use serde_json::{Value, json};

pub(in crate::project) mod fixtures;

pub(in crate::project) type Matrix = Vec<Vec<Complex>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::project) enum Kind
{
    Scattering,
    Impedance,
    Admittance,
}

pub(in crate::project) struct Diagnostic
{
    status: &'static str,
    condition: Option<f64>,
    residual: Option<f64>,
}

struct Inverse
{
    matrix: Matrix,
    scale: f64,
    condition: f64,
}

impl Kind
{
    pub fn parse(tag: &Value) -> Option<Self>
    {
        match tag.as_str()
        {
            Some("S") => Some(Self::Scattering),
            Some("Z") => Some(Self::Impedance),
            Some("Y") => Some(Self::Admittance),
            _ => None,
        }
    }

    pub fn tag(self) -> &'static str
    {
        match self
        {
            Self::Scattering => "S",
            Self::Impedance => "Z",
            Self::Admittance => "Y",
        }
    }

    pub fn unit(self) -> &'static str
    {
        match self
        {
            Self::Scattering => "1",
            Self::Impedance => "ohm",
            Self::Admittance => "S",
        }
    }
}

impl Diagnostic
{
    pub fn missing() -> Self
    {
        Self {status:"missing",condition:None,residual:None}
    }

    pub fn detail(&self) -> Value
    {
        json!({"status":self.status,"condition_number":self.condition,"relative_residual":self.residual})
    }
}

/// @brief 원래 규약의 실제 행렬 한 표본만 변환하며 실패 상태를 그대로 반환한다.
pub(in crate::project) fn convert(value: &Matrix, from: Kind, to: Kind, reference: &[f64]) -> (Option<Matrix>, Diagnostic)
{
    if from == to
    {
        return (Some(value.clone()),Diagnostic {status:"valid",condition:Some(1.0),residual:Some(0.0)});
    }
    match (from,to)
    {
        (Kind::Scattering, electrical) => from_scattering(value,reference,electrical),
        (electrical, Kind::Scattering) => to_scattering(value,reference,electrical),
        _ => reciprocal(value),
    }
}

/// @brief 이전 기준의 S에서 Z를 구하고 새 기준의 S를 계산해 두 진단을 함께 보존한다.
pub(in crate::project) fn renormalize(scattering: &Matrix, old: &[f64], new: &[f64]) -> (Option<Matrix>, Value)
{
    let (impedance, first) = convert(scattering, Kind::Scattering, Kind::Impedance, old);
    let Some(impedance) = impedance else
    {
        return (None,first.detail());
    };
    let (result, second) = convert(&impedance, Kind::Impedance, Kind::Scattering, new);
    let mut diagnostic = second.detail();
    diagnostic["first_conversion"] = first.detail();
    (result,diagnostic)
}

fn from_scattering(scattering: &Matrix, reference: &[f64], kind: Kind) -> (Option<Matrix>, Diagnostic)
{
    let size = scattering.len();
    let sign = if kind == Kind::Impedance {1.0} else {-1.0};
    let denominator = matrix(size, |i,j| subtract(identity(i,j),signed(scattering[i][j],sign)));
    let numerator = matrix(size, |i,j| add(identity(i,j),signed(scattering[i][j],sign)));
    let inverse = match checked_inverse(&denominator)
    {
        Ok(inverse) => inverse,
        Err(diagnostic) => return (None,diagnostic),
    };
    let normalized = multiply(&inverse.matrix, &matrix(size, |i,j| divide_real(numerator[i][j],inverse.scale)));
    let roots = reference.iter().map(|value| value.sqrt()).collect::<Vec<_>>();
    let result = matrix(size, |i,j| {
        if kind == Kind::Impedance
        {
            multiply_real(multiply_real(normalized[i][j],roots[i]),roots[j])
        }
        else
        {
            divide_real(divide_real(normalized[i][j],roots[i]),roots[j])
        }
    });
    let error = scattering_residual(&result,scattering,&roots,kind);
    check_residual(result,inverse.condition,error)
}

fn to_scattering(electrical: &Matrix, reference: &[f64], kind: Kind) -> (Option<Matrix>, Diagnostic)
{
    let size = electrical.len();
    let impedance = kind == Kind::Impedance;
    let diagonal = |i,j| {
        if i == j { [if impedance {reference[i]} else {1.0/reference[i]},0.0] } else { [0.0; 2] }
    };
    let denominator = matrix(size, |i,j| add(electrical[i][j],diagonal(i,j)));
    let numerator = matrix(size, |i,j| {
        if impedance {subtract(electrical[i][j],diagonal(i,j))} else {subtract(diagonal(i,j),electrical[i][j])}
    });
    let inverse = match checked_inverse(&denominator)
    {
        Ok(inverse) => inverse,
        Err(diagnostic) => return (None,diagnostic),
    };
    if component_max(electrical) == 0.0
    {
        // @brief 이상 단락 Z=0과 개방 Y=0의 대각 S는 정확히 반사된다.
        let reflection = if impedance {-1.0} else {1.0};
        let result = matrix(size, |i,j| signed(identity(i,j),reflection));
        return check_residual(result,inverse.condition,0.0);
    }
    let unweighted = multiply(&matrix(size, |i,j| divide_real(numerator[i][j],inverse.scale)), &inverse.matrix);
    let roots = reference.iter().map(|value| value.sqrt()).collect::<Vec<_>>();
    let result = matrix(size, |i,j| {
        if impedance
        {
            multiply_real(divide_real(unweighted[i][j],roots[i]),roots[j])
        }
        else
        {
            divide_real(multiply_real(unweighted[i][j],roots[i]),roots[j])
        }
    });
    let error = scattering_residual(electrical,&result,&roots,kind);
    check_residual(result,inverse.condition,error)
}

fn scattering_residual(electrical: &Matrix, scattering: &Matrix, roots: &[f64], kind: Kind) -> f64
{
    let size = electrical.len();
    let sign = if kind == Kind::Impedance {1.0} else {-1.0};
    let normalized = matrix(size, |i,j| {
        if kind == Kind::Impedance
        {
            divide_real(divide_real(electrical[i][j],roots[i]),roots[j])
        }
        else
        {
            multiply_real(multiply_real(electrical[i][j],roots[i]),roots[j])
        }
    });
    let left = multiply(&matrix(size, |i,j| subtract(identity(i,j),signed(scattering[i][j],sign))), &normalized);
    let right = matrix(size, |i,j| add(identity(i,j),signed(scattering[i][j],sign)));
    matrix_norm(&matrix(size, |i,j| subtract(left[i][j],right[i][j]))) / matrix_norm(&right).max(1e-300)
}

fn reciprocal(value: &Matrix) -> (Option<Matrix>, Diagnostic)
{
    let size = value.len();
    let inverse = match checked_inverse(value)
    {
        Ok(inverse) => inverse,
        Err(diagnostic) => return (None,diagnostic),
    };
    let result = matrix(size, |i,j| divide_real(inverse.matrix[i][j],inverse.scale));
    let reconstructed = multiply(value,&result);
    let difference = matrix(size, |i,j| subtract(reconstructed[i][j],identity(i,j)));
    let error = matrix_norm(&difference) / (size as f64).sqrt();
    check_residual(result,inverse.condition,error)
}

fn signed(value: Complex, sign: f64) -> Complex
{
    if sign == 1.0 {value} else {[-value[0],-value[1]]}
}

fn check_residual(result: Matrix, condition: f64, error: f64) -> (Option<Matrix>, Diagnostic)
{
    if !finite_matrix(&result) || !error.is_finite()
    {
        return (None,Diagnostic {status:"nonfinite",condition:Some(condition),residual:None});
    }
    if error > RESIDUAL_LIMIT
    {
        return (None,Diagnostic {status:"ill_conditioned",condition:Some(condition),residual:Some(error)});
    }
    (Some(result),Diagnostic {status:"valid",condition:Some(condition),residual:Some(error)})
}

fn checked_inverse(matrix_value: &Matrix) -> std::result::Result<Inverse, Diagnostic>
{
    let problem = |status,condition| Diagnostic {status,condition,residual:None};
    if !finite_matrix(matrix_value)
    {
        return Err(problem("nonfinite",None));
    }
    let scale = component_max(matrix_value);
    if scale == 0.0
    {
        return Err(problem("singular",None));
    }
    let size = matrix_value.len();
    let normalized = matrix(size, |i,j| divide_real(matrix_value[i][j],scale));
    let inverse = invert(&normalized).map_err(|status| problem(status,None))?;
    let inverse_scale = component_max(&inverse);
    let inverse_unit = matrix(size, |i,j| divide_real(inverse[i][j],inverse_scale));
    let inverse_sigma = singular_max(&inverse_unit) * inverse_scale;
    let largest = singular_max(&normalized);
    let condition = largest * inverse_sigma;
    let smallest = scale / inverse_sigma;
    if !condition.is_finite() || condition >= CONDITION_LIMIT || smallest <= MINIMUM_SINGULAR
    {
        return Err(problem("ill_conditioned",condition.is_finite().then_some(condition)));
    }
    Ok(Inverse {matrix:inverse,scale,condition})
}

fn invert(normalized: &Matrix) -> std::result::Result<Matrix, &'static str>
{
    let size = normalized.len();
    let mut work = normalized.iter().enumerate().map(|(i,row)| {
        let mut row = row.clone();
        row.extend((0..size).map(|j| identity(i,j)));
        row
    }).collect::<Matrix>();
    for column in 0..size
    {
        let pivot = (column..size).max_by(|&a,&b| magnitude(work[a][column]).total_cmp(&magnitude(work[b][column])))
            .ok_or("singular")?;
        let denominator = work[pivot][column];
        if magnitude(denominator) == 0.0
        {
            return Err("singular");
        }
        work.swap(column,pivot);
        for value in &mut work[column][column..]
        {
            *value = divide(*value,denominator);
        }
        let pivot_row = work[column].clone();
        for (index,row) in work.iter_mut().enumerate()
        {
            if index != column
            {
                let factor = row[column];
                for (value,known) in row[column..].iter_mut().zip(&pivot_row[column..])
                {
                    *value = subtract(*value, product(factor,*known));
                }
            }
        }
        if !finite_matrix(&work)
        {
            return Err("ill_conditioned");
        }
    }
    Ok(work.into_iter().map(|row| row[size..].to_vec()).collect())
}

fn matrix(size: usize, value: impl Fn(usize,usize) -> Complex) -> Matrix
{
    (0..size).map(|i| (0..size).map(|j| value(i,j)).collect()).collect()
}

fn multiply(left: &Matrix, right: &Matrix) -> Matrix
{
    matrix(left.len(), |i,j| (0..left.len()).fold([0.0;2], |sum,k| add(sum,product(left[i][k],right[k][j]))))
}

fn component_max(value: &Matrix) -> f64
{
    value.iter().flatten().flatten().map(|value| value.abs()).fold(0.0,f64::max)
}

fn finite_matrix(value: &Matrix) -> bool
{
    value.iter().flatten().flatten().all(|value| value.is_finite())
}

fn matrix_norm(value: &Matrix) -> f64
{
    value.iter().flatten().flatten().copied().fold(0.0,f64::hypot)
}

fn identity(i: usize, j: usize) -> Complex
{
    [if i == j {1.0} else {0.0},0.0]
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn zero_impedance_and_admittance_have_exact_reflection_with_unequal_references()
    {
        let zero = matrix(2, |_,_| [0.0;2]);
        for (kind,reflection) in [(Kind::Impedance,-1.0),(Kind::Admittance,1.0)]
        {
            let (result, diagnostic) = convert(&zero, kind, Kind::Scattering, &[54.0,83.0]);
            assert_eq!(result, Some(matrix(2, |i,j| signed(identity(i,j),reflection))));
            assert_eq!(diagnostic.status, "valid");
            assert_eq!(diagnostic.residual, Some(0.0));
        }
    }
}
