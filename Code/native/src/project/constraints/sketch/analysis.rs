//! @brief 기존 형상·급전과 구동 치수에서 추가할 독립 관계와 자유도를 계산한다.

use super::*;
use crate::project::network_import::quantity::unit_scale;
use std::f64::consts::FRAC_PI_2;

#[derive(Clone)]
pub(super) struct Variable
{
    pub(super) id: Value,
    pub(super) field: Field,
}

pub(super) struct Proposal
{
    pub(super) summary: Value,
    pub(super) plan: Vec<Value>,
    pub(super) observed: Vec<Value>,
}

pub(super) fn variables(model: &Model<'_>, selected: &[Value], include_bound: bool) -> Result<Vec<Variable>>
{
    let mut variables = Vec::new();
    for id in selected
    {
        let shape = model.shape(id)?;
        let row = model.source(id)?;
        variables.extend(fields_of(shape).iter().filter(|field| include_bound || field.raw(row).get("parameter_id").is_none())
            .map(|field| Variable {id:id.clone(),field:*field}));
    }
    Ok(variables)
}

/// @brief 참여 객체의 리터럴만 움직이는 중심 차분으로 관계의 국소 미분을 계산한다.
pub(super) fn matrix(model: &mut Model<'_>, variables: &[Variable], row: &Value) -> Result<Vec<Vec<f64>>>
{
    let refs = rows(&row["refs"]);
    let count = components(row);
    let mut matrix = vec![vec![0.0;variables.len()];count];
    for (column,variable) in variables.iter().enumerate()
    {
        if !refs.iter().any(|reference| reference["id"] == variable.id)
        {
            continue;
        }
        let shape = model.shape(&variable.id)?;
        let old = shape.field(variable.field.key)?;
        let mut step: f64 = match variable.field.angular
        {
            true => 1e-6,
            false => 1e-5,
        };
        if let Shape::Line {start,end} = shape
        {
            step = step.min(distance(start,end)/8.0);
        }
        else if matches!(variable.field.key,"radius" | "sweep")
        {
            step = step.min(old.abs()/8.0);
        }
        let (upper,lower) = (old+step,old-step);
        if upper == lower
        {
            return Err(Error::Resource("현재 수량의 정밀도로 스케치 자유도를 계산할 수 없습니다.").at_field("selection_ids"));
        }
        model.set_field(&variable.id,variable.field.key,upper)?;
        let plus = residual(model,row);
        model.set_field(&variable.id,variable.field.key,lower)?;
        let minus = residual(model,row);
        model.set_shape(&variable.id,shape);
        let (plus,minus) = (plus?,minus?);
        for index in 0..count
        {
            matrix[index][column] = (plus[index]-minus[index])/(upper-lower);
        }
    }
    Ok(matrix)
}

pub(super) fn components(row: &Value) -> usize
{
    match row["kind"].as_str()
    {
        Some("coincident" | "midpoint" | "mirror_points" | "concentric") => 2,
        _ => 1,
    }
}

pub(super) fn magnitude(row: &[f64]) -> f64
{
    row.iter().fold(0.0f64,|norm,value| norm.hypot(*value))
}

/// @brief 정규화한 직교 기저에 독립인 행만 더한다.
pub(super) fn append_basis(basis: &mut Vec<Vec<f64>>, rows: Vec<Vec<f64>>)
{
    for mut row in rows
    {
        let norm = magnitude(&row);
        if norm <= 1e-9
        {
            continue;
        }
        for value in &mut row
        {
            *value /= norm;
        }
        for _ in 0..2
        {
            for old in basis.iter()
            {
                let dot = row.iter().zip(old).map(|(a,b)| a*b).sum::<f64>();
                for (value,previous) in row.iter_mut().zip(old)
                {
                    *value -= dot*previous;
                }
            }
        }
        let remaining = magnitude(&row);
        if remaining > 1e-7
        {
            for value in &mut row
            {
                *value /= remaining;
            }
            basis.push(row);
        }
    }
}

fn basis_for(model: &mut Model<'_>, variables: &[Variable], equations: &[Value]) -> Result<Vec<Vec<f64>>>
{
    let mut basis = Vec::new();
    for equation in equations
    {
        append_basis(&mut basis,matrix(model,variables,equation)?);
    }
    Ok(basis)
}

fn scalar(model: &Model<'_>, id: &Value, field: &str) -> Result<Value>
{
    Ok(relation("scalar",&[proper_point(model,id)?],json!({"field":field,"value":model.shape(id)?.field(field)?})))
}

fn involves(row: &Value, selected: &[Value]) -> bool
{
    rows(&row["refs"]).iter().any(|anchor| selected.contains(&anchor["id"]))
}

pub(super) fn protected(document: &Value, selected: &[Value], skip: Option<&Value>) -> Vec<Value>
{
    groups(document).iter().filter(|group| Some(&group["id"]) != skip)
        .flat_map(|group| rows(&group["constraints"]).iter().chain(rows(&group["protected"])))
        .filter(|row| involves(row,selected)).cloned().collect()
}

/// @brief 기존 구동·결합 치수와 원호의 기본 반경 및 회전량을 보호한다.
pub(super) fn external_dimensions(document: &Value, model: &Model<'_>, selected: &[Value], released: &BTreeSet<String>,
    skip: Option<&Value>) -> Result<Vec<Value>>
{
    let mut linked = released.clone();
    for group in groups(document).iter().filter(|group| Some(&group["id"]) != skip)
    {
        for row in rows(&group["constraints"]).iter().filter(|row| row["kind"] == "equal_radius")
        {
            linked.extend(rows(&row["refs"]).iter().filter_map(|item| item["id"].as_str().map(str::to_owned)));
        }
    }
    let mut preserved = Vec::new();
    for id in selected
    {
        let shape = model.shape(id)?;
        let row = model.source(id)?;
        for field in fields_of(shape)
        {
            let default = matches!(shape,Shape::Arc {..}) &&
                (field.key == "sweep" || field.key == "radius" && !linked.contains(id.as_str().unwrap_or_default()));
            if default || field.raw(row).get("parameter_id").is_some()
            {
                preserved.push(scalar(model,id,field.key)?);
            }
        }
    }
    let mut tracked: Vec<(Value,Value)> = Vec::new();
    for record in rows(&document["extensions"]["rfad.precision-origin"]["records"])
    {
        let form = &record["values"];
        let key = form["dimension_key"].as_str().unwrap_or_default();
        if record["operation"] != "dimension_set" || !matches!(key,"line.length" | "arc.radius")
        {
            continue;
        }
        let Some(mm) = form["value"].as_f64().zip(form["unit"].as_str().and_then(|unit| unit_scale(unit,"length")))
            .map(|(value,scale)| value*scale/0.001)
        else
        {
            continue;
        };
        for id in rows(&record["selection_ids"]).iter().filter(|id| selected.contains(id))
        {
            let reference = proper_point(model,id)?;
            let row = match (key,model.shape(id)?)
            {
                ("line.length",Shape::Line {..}) => relation("length",&[reference],json!({"value":mm})),
                ("arc.radius",Shape::Arc {..}) => relation("scalar",&[reference],json!({"field":"radius","value":mm})),
                _ => continue,
            };
            if residual(model,&row)?[0].abs() <= TOLERANCE
            {
                if let Some((_,previous)) = tracked.iter_mut().find(|(key,_)| key == id)
                {
                    *previous = row;
                }
                else
                {
                    tracked.push((id.clone(),row));
                }
            }
        }
    }
    preserved.extend(tracked.into_iter().map(|(_,row)| row));
    Ok(preserved)
}

/// @brief 같은 층과 넷에서 원래 맞닿은 점·선분 및 급전의 조건을 수집한다.
pub(super) fn observed(document: &Value, model: &Model<'_>, selected: &[Value]) -> Result<(Vec<Value>,Vec<String>)>
{
    let mut endpoints = BTreeMap::new();
    for row in rows(&document["geometry"])
    {
        let id = &row["id"];
        let names: &[&str] = match row["kind"].as_str()
        {
            Some("pad") => &["center"],
            Some("arc_path" | "line_path") => &["start","end"],
            _ => continue,
        };
        let points = names.iter().map(|point| {
            let reference = anchor(id,point);
            let position = model.location(&reference)?;
            Ok((reference,position))
        }).collect::<Result<Vec<_>>>();
        match points
        {
            Ok(points) =>
            {
                endpoints.insert(id.as_str().unwrap_or_default(),(row,points));
            }
            Err(error) if selected.contains(id) => return Err(error),
            Err(_) => {}
        }
    }
    let endpoints = endpoints.into_values().collect::<Vec<_>>();
    let mut found = Vec::new();
    for (index,(left,a)) in endpoints.iter().enumerate()
    {
        for (right,b) in &endpoints[index+1..]
        {
            if !selected.contains(&left["id"]) && !selected.contains(&right["id"])
                || ["frame_id","layer_id","net_id"].iter().any(|key| left[*key] != right[*key])
            {
                continue;
            }
            for (first,p) in a
            {
                for (second,q) in b
                {
                    if distance(*p,*q) > TOLERANCE
                    {
                        continue;
                    }
                    let refs = [first.clone(),second.clone()];
                    found.push(relation("coincident",&refs,Value::Null));
                    if left["kind"] != "pad" && right["kind"] != "pad" && (left["kind"] == "arc_path" || right["kind"] == "arc_path")
                    {
                        let tangent = relation("tangent",&refs,Value::Null);
                        if residual(model,&tangent)?[0].abs() <= TOLERANCE
                        {
                            found.push(tangent);
                        }
                    }
                }
            }
            for (points,target) in [(a,right),(b,left)]
            {
                if target["kind"] != "line_path"
                {
                    continue;
                }
                let (start,end) = model.shape(&target["id"])?.line()?;
                let [dx,dy] = super::super::subtraction(end,start);
                let length = dx.hypot(dy);
                let line = anchor(&target["id"],"start");
                for (reference,point) in points
                {
                    let [x,y] = super::super::subtraction(*point,start);
                    let position = (dx*x+dy*y)/length;
                    let normal = (dx*y-dy*x)/length;
                    if position > TOLERANCE && position < length-TOLERANCE && normal.abs() <= TOLERANCE
                    {
                        found.push(relation("point_on_line",&[reference.clone(),line.clone()],Value::Null));
                    }
                }
            }
        }
    }
    let mut issues = Vec::new();
    for port in rows(&document["ports"])
    {
        for (end,field) in [("start","reference_geometry_id"),("stop","positive_geometry_id")]
        {
            if !selected.contains(&port[field])
            {
                continue;
            }
            let message = if port["direction"][2].as_f64() != Some(0.0)
            {
                "수직 급전 단자는 평면 스케치 선택에서 제외하세요.".to_owned()
            }
            else
            {
                let contact = relation("contact",&[proper_point(model,&port[field])?],json!({"port_id":port["id"],"end":end}));
                match residual(model,&contact)
                {
                    Ok(values) if values[0].abs() <= TOLERANCE =>
                    {
                        found.push(contact);
                        continue;
                    }
                    Ok(_) => "선택한 도체와 기존 급전 경계가 맞닿아 있지 않습니다.".to_owned(),
                    Err(error) =>
                    {
                        let message = error.to_string();
                        message.split_once(' ').map_or(message.as_str(),|(_,text)| text).to_owned()
                    }
                }
            };
            if !issues.contains(&message)
            {
                issues.push(message);
            }
        }
    }
    Ok((found,issues))
}

fn paired(model: &Model<'_>, selected: &[Value], datum: &Value, axis: &Value) -> Result<Vec<Value>>
{
    if selected.len() > 3
    {
        return Ok(Vec::new());
    }
    let mut sorted = selected.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|id| id.as_str());
    let mut proposals = Vec::new();
    for (index,left) in sorted.iter().enumerate()
    {
        for right in &sorted[index+1..]
        {
            let refs = [proper_point(model,left)?,proper_point(model,right)?];
            let kinds: &[&str] = match (model.shape(left)?,model.shape(right)?)
            {
                (Shape::Line {..},Shape::Line {..}) => &["equal_length","lines_parallel","lines_perpendicular"],
                (Shape::Arc {..},Shape::Arc {..}) => &["concentric","equal_radius"],
                _ => &[],
            };
            proposals.extend(kinds.iter().map(|kind| relation(kind,&refs,Value::Null)));
            if datum["id"] == **left || datum["id"] == **right
            {
                continue;
            }
            for lp in anchors(model.source(left)?)
            {
                for rp in anchors(model.source(right)?)
                {
                    let refs = [anchor(left,lp),anchor(right,rp),datum.clone()];
                    if distance(model.location(&refs[0])?,model.location(&refs[1])?) <= TOLERANCE
                    {
                        continue;
                    }
                    let row = relation("mirror_points",&refs,json!({"axis":axis}));
                    if maximum(residual(model,&row)?) <= TOLERANCE
                    {
                        proposals.push(row);
                    }
                }
            }
        }
    }
    Ok(proposals)
}

fn simple_proposals(model: &Model<'_>, selected: &[Value], datum: &Value, axis: &Value) -> Result<Vec<Value>>
{
    let origin = model.location(datum)?;
    let fixed = axis.as_str().unwrap_or_default();
    let (cross,axis_angle) = match fixed
    {
        "x" => ("y",0.0),
        _ => ("x",FRAC_PI_2),
    };
    let axes = [fixed,cross];
    let mut proposals = axes.iter().map(|direction| relation("fixed",std::slice::from_ref(datum),
        json!({"axis":direction,"value":origin[usize::from(*direction != "x")]}))).collect::<Vec<_>>();
    for id in selected
    {
        let first = proper_point(model,id)?;
        let shape = model.shape(id)?;
        let refs = std::slice::from_ref(&first);
        match shape
        {
            Shape::Line {start,end} =>
            {
                proposals.push(relation("parallel",refs,json!({"axis":axis})));
                proposals.push(relation("perpendicular",refs,json!({"axis":axis})));
                let angle = shape.orientation(&first["point"])?-axis_angle;
                proposals.push(relation("angle",refs,json!({"axis":axis,"value":super::super::wrapped(angle)})));
                proposals.push(relation("length",refs,json!({"value":distance(start,end)})));
            }
            Shape::Arc {..} => proposals.push(scalar(model,id,"start")?),
            Shape::Pad {rotation:Some(_),..} => proposals.push(scalar(model,id,"rotation")?),
            Shape::Pad {rotation:None,..} => {}
        }
        if first != *datum
        {
            let position = model.location(&first)?;
            for direction in axes
            {
                let coordinate = usize::from(direction != "x");
                proposals.push(relation("offset",&[first.clone(),datum.clone()],
                    json!({"axis":direction,"value":position[coordinate]-origin[coordinate]})));
            }
        }
    }
    Ok(proposals)
}

pub(super) fn maximum(values: [f64;2]) -> f64
{
    values[0].abs().max(values[1].abs())
}

pub(super) fn unique(rows: impl IntoIterator<Item=Value>) -> Result<Vec<Value>>
{
    let mut seen = BTreeMap::new();
    let mut equations = Vec::new();
    for row in rows
    {
        let key = canonical_hash(&row)?;
        if let Some(index) = seen.get(&key).copied()
        {
            equations[index] = row;
        }
        else
        {
            seen.insert(key,equations.len());
            equations.push(row);
        }
    }
    Ok(equations)
}

fn release_pair(shared: &mut BTreeSet<String>, row: &Value)
{
    shared.extend(rows(&row["refs"]).iter().filter_map(|value| value["id"].as_str().map(str::to_owned)));
}

/// @brief 요청 후보와 기존 관계를 같은 순서로 선형화해 추가 가능한 독립 관계를 검토한다.
pub(super) fn analyze(document: &Value, names: &Names, setup: &Value, requested: Option<&[Value]>, skip: Option<&Value>) -> Result<Proposal>
{
    let mut model = Model::new(document);
    let selected = rows(&setup["selection_ids"]);
    let variables = variables(&model,selected,true)?;
    let (observed,mut issues) = observed(document,&model,selected)?;
    let mut preserved = observed.clone();
    preserved.extend(protected(document,selected,skip));
    let paired = paired(&model,selected,&setup["datum"],&setup["axis"])?;
    let requested_keys = requested.into_iter().flatten().filter_map(Value::as_str).collect::<BTreeSet<_>>();
    let mut shared = BTreeSet::new();
    for row in paired.iter().filter(|row| row["kind"] == "equal_radius")
    {
        if requested_keys.contains(canonical_hash(row)?.as_str())
        {
            release_pair(&mut shared,row);
        }
    }
    let dimensions = external_dimensions(document,&model,selected,&shared,skip)?;
    let existing = unique(dimensions.into_iter().chain(preserved.iter().cloned()))?;
    let existing_keys = existing.iter().map(canonical_hash).collect::<Result<BTreeSet<_>>>()?;
    let mut basis = basis_for(&mut model,&variables,&existing)?;
    let mut previous = basis.clone();
    if !shared.is_empty()
    {
        for row in external_dimensions(document,&model,selected,&BTreeSet::new(),skip)?
        {
            if !existing_keys.contains(&canonical_hash(&row)?)
            {
                append_basis(&mut previous,matrix(&mut model,&variables,&row)?);
            }
        }
    }
    let size = variables.len();
    let mut proposals = Vec::new();
    let mut plan = Vec::new();
    let mut used = BTreeSet::new();
    let radial = shared.iter().map(|id| scalar(&model,&json!(id),"radius")).collect::<Result<Vec<_>>>()?;
    for row in paired.iter().cloned().chain(radial).chain(simple_proposals(&model,selected,&setup["datum"],&setup["axis"])?)
    {
        let key = canonical_hash(&row)?;
        used.insert(key.clone());
        let title = label(document,names,&row);
        let mut chosen = requested_keys.contains(key.as_str());
        let mut candidate = basis.clone();
        let (mut state,reason) = if maximum(residual(&model,&row)?) > TOLERANCE
        {
            ("conflict","현재 형상의 치수나 방향과 맞지 않습니다.")
        }
        else
        {
            let derivative = matrix(&mut model,&variables,&row)?;
            append_basis(&mut candidate,derivative.clone());
            let mut independent = candidate.len() > basis.len();
            if !independent && row["kind"] == "equal_radius" && !chosen && !existing_keys.contains(&key)
            {
                let mut released = shared.clone();
                release_pair(&mut released,&row);
                let mut equations = external_dimensions(document,&model,selected,&released,skip)?;
                equations.extend(preserved.iter().chain(&plan).cloned());
                let mut alternate = basis_for(&mut model,&variables,&equations)?;
                let rank = alternate.len();
                append_basis(&mut alternate,derivative);
                independent = alternate.len() > rank;
            }
            if independent
            {
                ("available","")
            }
            else
            {
                ("redundant","기존 치수 또는 앞선 선택과 중복됩니다.")
            }
        };
        if state == "available" && (chosen || requested.is_none() && !paired.contains(&row))
        {
            state = "selected";
            chosen = true;
            plan.push(row);
            basis = candidate;
        }
        else if chosen
        {
            issues.push(format!("{title} / {reason}"));
        }
        proposals.push(json!({"id":key,"label":title,"state":state,"selected":chosen,"reason":reason}));
    }
    if requested_keys.iter().any(|key| !used.contains(*key))
    {
        return Err(Error::Conflict("선택한 제안이 현재 기준과 다릅니다. 다시 검토하세요.").at_field("requested"));
    }
    let summary = json!({"variables":size,"before":size.saturating_sub(previous.len()),"after":size.saturating_sub(basis.len()),
        "proposals":proposals,"existing":existing.iter().map(|row| label(document,names,row)).collect::<Vec<_>>(),"conflicts":issues});
    Ok(Proposal {summary,plan,observed})
}
