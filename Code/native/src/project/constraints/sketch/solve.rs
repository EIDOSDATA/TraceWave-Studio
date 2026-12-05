//! @brief 선·원호·패드 스케치의 구동 치수를 제한된 반복의 최소 제곱으로 푼다.

use super::*;
use super::analysis::{Variable,append_basis,components,external_dimensions,magnitude,matrix,maximum,observed,unique,variables};
use std::f64::consts::{PI,TAU};

pub(super) struct Solve
{
    pub(super) summary: Value,
    pub(super) group: Value,
    pub(super) geometry: Vec<Value>,
}

/// @brief 감쇠 항을 둔 QR 회전으로 현재 잔차의 최소 제곱 증분을 구한다.
fn step(matrix: &[Vec<f64>], residuals: &[f64], size: usize) -> Vec<f64>
{
    let mut upper = vec![vec![0.0f64;size];size];
    let mut rhs = vec![0.0;size];
    for (index,row) in upper.iter_mut().enumerate()
    {
        row[index] = 1e-5;
    }
    for (row,residual) in matrix.iter().zip(residuals)
    {
        let mut vector = row.clone();
        let mut target = -*residual;
        for index in 0..size
        {
            let lower = vector[index];
            if lower == 0.0
            {
                continue;
            }
            let pivot = &mut upper[index];
            let scale = pivot[index].hypot(lower);
            let (cos,sin) = (pivot[index]/scale,lower/scale);
            pivot[index] = scale;
            for (right,left) in pivot[index+1..].iter_mut().zip(&mut vector[index+1..])
            {
                (*right,*left) = (cos * *right+sin * *left,cos * *left-sin * *right);
            }
            (rhs[index],target) = (cos*rhs[index]+sin*target,cos*target-sin*rhs[index]);
        }
    }
    for index in (0..size).rev()
    {
        let trailing = upper[index][index+1..].iter().zip(&rhs[index+1..]).map(|(a,b)| a*b).sum::<f64>();
        rhs[index] = (rhs[index]-trailing)/upper[index][index];
    }
    rhs
}

fn coordinates_valid(model: &Model<'_>, selected: &[Value]) -> Result<bool>
{
    for id in selected
    {
        let shape = model.shape(id)?;
        for field in fields_of(shape)
        {
            let value = shape.field(field.key)?;
            if !value.is_finite() || !field.angular && value.abs() > 1e6
            {
                return Ok(false);
            }
        }
        match shape
        {
            Shape::Line {start,end} if distance(start,end) <= TOLERANCE => return Ok(false),
            Shape::Arc {radius,sweep,..} if radius <= TOLERANCE || sweep.abs() <= TOLERANCE || sweep.abs() > TAU => return Ok(false),
            _ => {}
        }
    }
    Ok(true)
}

fn jacobian(model: &mut Model<'_>, variables: &[Variable], equations: &[Value]) -> Result<Vec<Vec<f64>>>
{
    let mut rows = Vec::new();
    for row in equations
    {
        rows.extend(matrix(model,variables,row)?);
    }
    Ok(rows)
}

fn deviations(model: &Model<'_>, equations: &[Value]) -> Result<Vec<f64>>
{
    let mut values = Vec::new();
    for row in equations
    {
        let result = residual(model,row)?;
        values.extend_from_slice(&result[..components(row)]);
    }
    Ok(values)
}

fn max_abs(values: &[f64]) -> f64
{
    values.iter().fold(0.0f64,|maximum,value| maximum.max(value.abs()))
}

fn dof(jacobian: &[Vec<f64>], size: usize) -> usize
{
    let mut basis = Vec::new();
    append_basis(&mut basis,jacobian.to_vec());
    size.saturating_sub(basis.len())
}

/// @brief 이동한 리터럴만 바꾸고 사용자 표시 단위와 원문 출처를 보존한다.
fn changes(original: &Model<'_>, solved: &Model<'_>, selected: &[Value]) -> Result<(Vec<Value>,Vec<Value>)>
{
    let mut geometry = Vec::new();
    let mut views = Vec::new();
    for id in selected
    {
        let old = original.source(id)?;
        let mut new = old.clone();
        let before = original.shape(id)?;
        let after = solved.shape(id)?;
        for field in fields_of(before)
        {
            let (mut from,mut to) = (before.field(field.key)?,after.field(field.key)?);
            if (to-from).abs() <= TOLERANCE/100.0
            {
                continue;
            }
            let (unit,scale) = if field.angular
            {
                from = from.to_degrees();
                to = to.to_degrees();
                ("deg",PI/180.0)
            }
            else
            {
                ("mm",0.001)
            };
            let mut quantity = field.raw(old).clone();
            if quantity.get("parameter_id").is_some()
            {
                return Err(Error::Conflict("매개변수에 연결된 치수입니다. 해당 매개변수를 편집하십시오.").at_field("geometry"));
            }
            let si = to*scale+0.0;
            if quantity["value_si"].as_f64() != Some(si)
            {
                quantity["value_si"] = json!(si);
                quantity["status"] = json!("user_entered");
            }
            if let Some(index) = field.component
            {
                new[field.source][index] = quantity;
            }
            else
            {
                new[field.source] = quantity;
            }
            views.push(json!({"id":id,"name":old.get("name").unwrap_or(id),"field":field.label,
                "before":from,"after":to,"unit":unit}));
        }
        if new != *old
        {
            geometry.push(json!({"before":old,"after":new}));
        }
    }
    Ok((geometry,views))
}

/// @brief 원래 급전, 결합 변수와 다른 그룹의 관계를 유지하며 선택 치수들을 함께 편집한다.
pub(super) fn solve(document: &Value, names: &Names, group: &Value, edits: &[Value]) -> Result<Solve>
{
    let original = Model::new(document);
    let mut model = Model::new(document);
    let mut replacement = group.clone();
    let selected = rows(&group["selection_ids"]);
    let dims = dimensions(document,names,group);
    for edit in edits
    {
        let id = &edit["index"];
        let index = id.as_u64().and_then(|value| usize::try_from(value).ok())
            .ok_or(Error::Schema("구동 치수가 있는 행을 선택하세요.").at_field("edits"))?;
        let dim = dims.iter().find(|row| row["index"] == *id)
            .ok_or(Error::Schema("구동 치수가 있는 행을 선택하세요.").at_field("edits"))?;
        let row = &mut replacement["constraints"][index];
        let target = edit["value"].as_f64().ok_or(Error::Schema("구동 치수를 입력하세요.").at_field("edits"))?;
        if target.abs() > 1e6 || (row["kind"] == "length" || row["field"] == "radius") && target <= TOLERANCE
        {
            return Err(Error::Geometry("구동 치수의 유효 범위를 확인하세요.").at_field("edits"));
        }
        if dim["value"].as_f64() != Some(target)
        {
            row["value"] = if dim["unit"] == "deg"
            {
                json!(target.to_radians())
            }
            else
            {
                edit["value"].clone()
            };
        }
    }
    if replacement == *group
    {
        return Err(Error::Conflict("바꿀 구동 치수를 입력하세요.").at_field("edits"));
    }
    let (observations,mut issues) = observed(document,&model,selected)?;
    let mut equations = external_dimensions(document,&model,selected,&BTreeSet::new(),None)?;
    equations.extend(observations);
    for stored in groups(document)
    {
        let current = if stored["id"] == group["id"]
        {
            &replacement
        }
        else
        {
            stored
        };
        equations.extend(rows(&current["constraints"]).iter().chain(rows(&current["protected"]))
            .filter(|row| rows(&row["refs"]).iter().any(|anchor| selected.contains(&anchor["id"]))).cloned());
    }
    let equations = unique(equations)?;
    let variables = variables(&model,selected,false)?;
    let size = variables.len();
    let mut deviations_now = deviations(&model,&equations)?;
    let mut linearization = jacobian(&mut model,&variables,&equations)?;
    let before = dof(&linearization,size);
    let mut iterations = 0;
    while issues.is_empty() && size > 0 && max_abs(&deviations_now) > TOLERANCE/10.0 && iterations < 48
    {
        let delta = step(&linearization,&deviations_now,size);
        let initial = variables.iter().map(|var| model.shape(&var.id)?.field(var.field.key)).collect::<Result<Vec<_>>>()?;
        let norm = magnitude(&deviations_now);
        let mut accepted = false;
        for division in 0..14
        {
            let factor = 0.5f64.powi(division);
            for ((var,start),correction) in variables.iter().zip(&initial).zip(&delta)
            {
                model.set_field(&var.id,var.field.key,start+correction*factor)?;
            }
            if coordinates_valid(&model,selected)?
            {
                let candidate = deviations(&model,&equations)?;
                if magnitude(&candidate) < norm
                {
                    deviations_now = candidate;
                    accepted = true;
                    break;
                }
            }
        }
        if !accepted
        {
            for (var,start) in variables.iter().zip(initial)
            {
                model.set_field(&var.id,var.field.key,start)?;
            }
            break;
        }
        iterations += 1;
        linearization = jacobian(&mut model,&variables,&equations)?;
    }
    for equation in &equations
    {
        if maximum(residual(&model,equation)?) > TOLERANCE
        {
            issues.push(label(document,names,equation));
        }
    }
    let mut summary = json!({"variables":size,"before":before,"after":dof(&linearization,size),"iterations":iterations,
        "max_residual":max_abs(&deviations_now),"proposals":[],"existing":[],"conflicts":issues,"geometry_changes":[]});
    let geometry = if issues.is_empty()
    {
        let (geometry,view) = changes(&original,&model,selected)?;
        summary["geometry_changes"] = json!(view);
        geometry
    }
    else
    {
        Vec::new()
    };
    Ok(Solve {summary,group:replacement,geometry})
}
