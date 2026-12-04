//! @brief 명시 양의 실수 Z0를 사용하는 복소 S→Z→S 재정규화다.

use super::operations::{real_references, require_basis};
use crate::project::network_page::singular_max;
use crate::{Error, Result};
use serde_json::{Value, json};

const CONDITION_LIMIT: f64 = 1e9;
const RESIDUAL_LIMIT: f64 = 1e-8;
const MINIMUM_SINGULAR: f64 = 1e-12;
type Complex = [f64; 2];
type Matrix = Vec<Vec<Complex>>;

struct Diagnostic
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

impl Diagnostic
{
    fn detail(&self) -> Value
    {
        json!({"status":self.status,"condition_number":self.condition,"relative_residual":self.residual})
    }
}

pub(super) fn run(dataset: &mut Value, references: &Value, input_hash: &str, operation_index: usize)
    -> Result<(Value, Vec<Value>)>
{
    require_basis(dataset)?;
    let frequency = dataset["frequency_hz"].as_array().ok_or(Error::Integrity("재정규화 자료의 주파수 축이 없습니다."))?;
    let ports = dataset["port_ids"].as_array().ok_or(Error::Integrity("재정규화 자료의 포트 축이 없습니다."))?.len();
    let mut diagnostics = Vec::with_capacity(frequency.len());
    let mut values = Vec::with_capacity(frequency.len());
    let mut masks = Vec::with_capacity(frequency.len());
    let mut statuses = Vec::with_capacity(frequency.len());
    for (index, hz) in frequency.iter().enumerate()
    {
        let old = real_references(&dataset["z0_ohm"][index])?;
        let new = real_references(&references[index])?;
        let mask = &dataset["valid_mask"][index];
        let missing = mask.as_array().into_iter().flatten().flat_map(|row| row.as_array().into_iter().flatten())
            .any(|value| value != true);
        let (result, mut diagnostic) = if missing
        {
            (None,Diagnostic {status:"missing",condition:None,residual:None}.detail())
        }
        else
        {
            let scattering: Matrix = serde_json::from_value(dataset["values_ri"][index].clone())?;
            renormalize(&scattering, &old, &new)
        };
        let valid = result.is_some();
        let status = diagnostic["status"].as_str().ok_or(Error::Integrity("재정규화 표본의 상태가 없습니다."))?;
        values.push(result.map_or_else(|| json!(vec![vec![Value::Null;ports];ports]),|matrix| json!(matrix)));
        masks.push(vec![vec![valid;ports];ports]);
        statuses.push(json!(vec![vec![status;ports];ports]));
        diagnostic["operation_index"] = json!(operation_index);
        diagnostic["frequency_hz"] = hz.clone();
        diagnostics.push(diagnostic);
    }

    let engine = json!({"name":"TraceWave Rust","version":env!("CARGO_PKG_VERSION"),"runtime_checked":true,"available":true,
        "condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
    let origin = dataset["sample_origin"].clone();
    let options = json!({"operation":"renormalize","z0_ohm":references});
    if dataset["provenance"].get("network_operations").is_none()
    {
        dataset["provenance"]["network_operations"] = json!([]);
    }
    dataset["provenance"]["network_operations"].as_array_mut().filter(|items| items.len() < 32)
        .ok_or(Error::Resource("파생 연산의 출처 상한을 초과했습니다."))?
        .push(json!({"input_hash":input_hash,"options":options,"engine":engine,"source_sample_origin":origin}));
    dataset["values_ri"] = Value::Array(values);
    dataset["valid_mask"] = json!(masks);
    dataset["sample_status"] = Value::Array(statuses);
    dataset["sample_origin"] = json!(vec!["derived";diagnostics.len()]);
    dataset["z0_ohm"] = references.clone();
    let lineage = json!({"kind":"renormalize","source_sample_origin":origin,"engine":engine,"input_hash":input_hash});
    Ok((lineage,diagnostics))
}

fn renormalize(scattering: &Matrix, old: &[f64], new: &[f64]) -> (Option<Matrix>, Value)
{
    let (impedance, first) = to_impedance(scattering, old);
    let Some(impedance) = impedance else
    {
        return (None,first.detail());
    };
    let (result, second) = to_scattering(&impedance, new);
    let mut diagnostic = second.detail();
    diagnostic["first_conversion"] = first.detail();
    (result,diagnostic)
}

fn to_impedance(scattering: &Matrix, reference: &[f64]) -> (Option<Matrix>, Diagnostic)
{
    let size = scattering.len();
    let denominator = matrix(size, |i,j| subtract(identity(i,j),scattering[i][j]));
    let numerator = matrix(size, |i,j| add(identity(i,j),scattering[i][j]));
    let inverse = match checked_inverse(&denominator)
    {
        Ok(inverse) => inverse,
        Err(diagnostic) => return (None,diagnostic),
    };
    let normalized = multiply(&inverse.matrix, &matrix(size, |i,j| divide_real(numerator[i][j],inverse.scale)));
    let roots = reference.iter().map(|value| value.sqrt()).collect::<Vec<_>>();
    let impedance = matrix(size, |i,j| multiply_real(multiply_real(normalized[i][j],roots[i]),roots[j]));
    check_residual(impedance, inverse.condition, scattering, reference, true)
}

fn to_scattering(impedance: &Matrix, reference: &[f64]) -> (Option<Matrix>, Diagnostic)
{
    let size = impedance.len();
    let diagonal = |i,j| [if i == j {reference[i]} else {0.0},0.0];
    let denominator = matrix(size, |i,j| add(impedance[i][j],diagonal(i,j)));
    let numerator = matrix(size, |i,j| subtract(impedance[i][j],diagonal(i,j)));
    let inverse = match checked_inverse(&denominator)
    {
        Ok(inverse) => inverse,
        Err(diagnostic) => return (None,diagnostic),
    };
    let unweighted = multiply(&matrix(size, |i,j| divide_real(numerator[i][j],inverse.scale)), &inverse.matrix);
    let roots = reference.iter().map(|value| value.sqrt()).collect::<Vec<_>>();
    let result = matrix(size, |i,j| multiply_real(divide_real(unweighted[i][j],roots[i]),roots[j]));
    check_residual(result, inverse.condition, impedance, reference, false)
}

fn check_residual(result: Matrix, condition: f64, prior: &Matrix, reference: &[f64], result_is_impedance: bool)
    -> (Option<Matrix>, Diagnostic)
{
    let (impedance, scattering) = if result_is_impedance {(&result,prior)} else {(prior,&result)};
    let size = result.len();
    let roots = reference.iter().map(|value| value.sqrt()).collect::<Vec<_>>();
    let normalized = matrix(size, |i,j| divide_real(divide_real(impedance[i][j],roots[i]),roots[j]));
    let left = multiply(&matrix(size, |i,j| subtract(identity(i,j),scattering[i][j])), &normalized);
    let right = matrix(size, |i,j| add(identity(i,j),scattering[i][j]));
    let difference = matrix(size, |i,j| subtract(left[i][j],right[i][j]));
    let error = matrix_norm(&difference) / matrix_norm(&right).max(1e-300);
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

fn magnitude([real,imag]: Complex) -> f64
{
    real.hypot(imag)
}

fn identity(i: usize, j: usize) -> Complex
{
    [if i == j {1.0} else {0.0},0.0]
}

fn add(a: Complex, b: Complex) -> Complex
{
    [a[0]+b[0],a[1]+b[1]]
}

fn subtract(a: Complex, b: Complex) -> Complex
{
    [a[0]-b[0],a[1]-b[1]]
}

fn product([ar,ai]: Complex, [br,bi]: Complex) -> Complex
{
    [ar*br-ai*bi,ar*bi+ai*br]
}

fn multiply_real([real,imag]: Complex, factor: f64) -> Complex
{
    [real*factor,imag*factor]
}

fn divide_real([real,imag]: Complex, divisor: f64) -> Complex
{
    [real/divisor,imag/divisor]
}

fn divide(a: Complex, b: Complex) -> Complex
{
    let scale = b[0].abs().max(b[1].abs());
    let [r,i] = divide_real(b,scale);
    divide_real(product(divide_real(a,scale),[r,-i]),r*r+i*i)
}
