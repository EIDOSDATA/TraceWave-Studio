//! @brief 두 포트의 전송 행렬에서 양쪽 치구를 풀고 원래 결합 잔차를 검사한다.

use super::{Matrix, MINIMUM_SINGULAR, RESIDUAL_LIMIT, checked_inverse, finite_matrix, matrix, multiply};
use crate::project::network_math::{ONE, divide, divide_real, magnitude, multiply_real, product, subtract};
use serde_json::{Value, json};

pub(in crate::project) fn remove(left: &Matrix, measured: &Matrix, right: &Matrix) -> (Option<Matrix>, Value)
{
    let invalid = |status: &str, reason: &str, conditions: [Option<f64>;2]| {
        (None,json!({"status":status,"reason":reason,"fixture_condition_numbers":conditions,"relative_residual":null}))
    };
    let mut conditions = [None;2];
    let forward = [left,measured,right].map(|value| magnitude(value[1][0]));
    if forward.iter().any(|value| *value <= MINIMUM_SINGULAR)
    {
        let status = if forward.contains(&0.0) {"singular"} else {"ill_conditioned"};
        return invalid(status,"forward_transmission",conditions);
    }
    let [start,combined,stop] = [left,measured,right].map(to_transfer);
    if [&start,&combined,&stop].iter().any(|value| !finite_matrix(value))
    {
        return invalid("nonfinite","derived_scattering",conditions);
    }
    let start_inverse = match checked_inverse(&start)
    {
        Ok(value) => value,
        Err(diagnostic) =>
        {
            conditions[0] = diagnostic.condition;
            return invalid(diagnostic.status,"fixture_transfer",conditions);
        }
    };
    conditions[0] = Some(start_inverse.condition);
    let stop_inverse = match checked_inverse(&stop)
    {
        Ok(value) => value,
        Err(diagnostic) =>
        {
            conditions[1] = diagnostic.condition;
            return invalid(diagnostic.status,"fixture_transfer",conditions);
        }
    };
    conditions[1] = Some(stop_inverse.condition);
    let unleft = multiply(&start_inverse.matrix, &matrix(2, |i,j| divide_real(combined[i][j],start_inverse.scale)));
    let transfer = multiply(&matrix(2, |i,j| divide_real(unleft[i][j],stop_inverse.scale)), &stop_inverse.matrix);
    let forward = magnitude(transfer[1][1]);
    if forward <= MINIMUM_SINGULAR
    {
        let status = if forward == 0.0 {"singular"} else {"ill_conditioned"};
        return invalid(status,"derived_transfer",conditions);
    }
    let result = to_scattering(&transfer);
    if !finite_matrix(&result)
    {
        return invalid("nonfinite","derived_scattering",conditions);
    }
    let reconstructed = multiply(&multiply(&start,&to_transfer(&result)),&stop);
    let error = maximum(&matrix(2, |i,j| subtract(reconstructed[i][j],combined[i][j]))) / maximum(&combined).max(1e-30);
    if !error.is_finite() || error > RESIDUAL_LIMIT
    {
        return (None,json!({"status":"ill_conditioned","reason":"cascade_residual","fixture_condition_numbers":conditions,
            "relative_residual":error.is_finite().then_some(error)}));
    }
    (Some(result),json!({"status":"valid","fixture_condition_numbers":conditions,"relative_residual":error}))
}

fn to_transfer(scattering: &Matrix) -> Matrix
{
    let inverse = divide(ONE,scattering[1][0]);
    let reflected = product(inverse,scattering[1][1]);
    vec![vec![subtract(scattering[0][1],product(scattering[0][0],reflected)),product(scattering[0][0],inverse)],
        vec![multiply_real(reflected,-1.0),inverse]]
}

fn to_scattering(transfer: &Matrix) -> Matrix
{
    let inverse = divide(ONE,transfer[1][1]);
    let reflected = product(inverse,transfer[1][0]);
    vec![vec![product(transfer[0][1],inverse),subtract(transfer[0][0],product(transfer[0][1],reflected))],
        vec![inverse,multiply_real(reflected,-1.0)]]
}

fn maximum(value: &Matrix) -> f64
{
    if finite_matrix(value)
    {
        value.iter().flatten().copied().map(magnitude).fold(0.0,f64::max)
    }
    else
    {
        f64::NAN
    }
}
