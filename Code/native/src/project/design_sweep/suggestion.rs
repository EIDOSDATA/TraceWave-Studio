//! @brief 봉인 평가가 있는 인접 후보를 사용해 검토할 다음 원래 입력을 제안한다.

use super::circuit_preview::{physical_model, planned_circuit_row};
use super::preview_input::CircuitSweepInput;
use super::*;
use crate::project::network_import::sweep_value_text;
use num_rational::BigRational;
use num_traits::ToPrimitive;

#[derive(Clone,PartialEq)]
enum Coordinate
{
    Numeric(f64),
    State(String),
    Missing,
}

/// @brief 한 수치 축의 인접 후보 사이에서 아직 검토하지 않은 중점 하나를 반환한다.
pub(super) fn next_candidate(study: Uuid, specification: &Value, document: &Value, circuit: &Value, ranked: &[Value]) -> Result<Value>
{
    let input = CircuitSweepInput::parse(specification,document,circuit)?;
    let axes = input.normalized["variables"].as_array().expect("검토한 후보 축");
    let grid = axes.iter().map(|axis| {
        axis["values"].as_array().expect("검토한 축 값").iter().map(|value| {
            if let Some(state) = value.as_str()
            {
                Coordinate::State(state.to_owned())
            }
            else
            {
                value["value_si"].as_f64().map_or(Coordinate::Missing,Coordinate::Numeric)
            }
        }).collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    let indices = (0..input.count).map(|ordinal| input.indices(ordinal)).collect::<Vec<_>>();
    let points = indices.iter().map(|point| point.iter().zip(&grid)
        .map(|(index,values)| values[*index].clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let numeric = grid.iter().map(|axis| {
        let mut result = axis.iter().map(|value| {
            let Coordinate::Numeric(number) = value else { return None; };
            Some(*number)
        }).collect::<Option<Vec<_>>>()?;
        result.sort_by(f64::total_cmp);
        result.dedup();
        Some(result)
    }).collect::<Vec<_>>();
    let ranked = ranked.iter().map(|row| {
        let ordinal = row["ordinal"].as_u64().expect("순위 후보의 원래 순번") as usize;
        (ordinal,&row["assessment_sha256"])
    }).collect::<Vec<_>>();
    let model = physical_model(document)?;
    for &(basis,first_hash) in &ranked
    {
        let pivot = &points[basis];
        let mut neighbors = Vec::new();
        for (axis,values) in numeric.iter().enumerate()
        {
            let (Some(values),Coordinate::Numeric(value)) = (values,&pivot[axis]) else
            {
                continue;
            };
            let position = values.partition_point(|other| other < value);
            for index in [position.checked_sub(1),Some(position+1)].into_iter().flatten()
            {
                if let Some(&neighbor) = values.get(index)
                {
                    let mut peer = pivot.clone();
                    peer[axis] = Coordinate::Numeric(neighbor);
                    if let Some(rank) = ranked.iter().position(|(ordinal,_)| points[*ordinal] == peer)
                    {
                        neighbors.push((rank,axis,neighbor));
                    }
                }
            }
        }
        neighbors.sort_by_key(|(position,axis,_)| (*position,*axis));
        for (position,axis,neighbor) in neighbors
        {
            let Coordinate::Numeric(start) = pivot[axis] else { continue; };
            let (end_a,end_b) = (BigRational::from_float(start),BigRational::from_float(neighbor));
            let Some(middle) = end_a.zip(end_b).and_then(|(a,b)| ((a+b)/BigRational::from_integer(2.into())).to_f64()) else
            {
                continue;
            };
            let mut coordinate = pivot.clone();
            coordinate[axis] = Coordinate::Numeric(middle);
            if points.contains(&coordinate)
            {
                continue;
            }
            let (neighbor_ordinal,neighbor_hash) = ranked[position];
            let original = &axes[axis]["values"][indices[basis][axis]];
            let quantity = json!({"value_si":middle,"dimension":original["dimension"],"display_unit":original["display_unit"],
                "status":"estimated","source_refs":[format!("TraceWave {study} 후보 {}, {}",basis+1,neighbor_ordinal+1)]});
            let mut proposed = input.normalized.clone();
            let name: String = specification["name"].as_str().expect("검토한 연구 이름").chars().take(245).collect();
            proposed["name"] = json!(format!("{name} / 후속 후보"));
            proposed["combination"] = json!("cartesian");
            proposed["rows"] = json!([]);
            for (index,values) in axes.iter().enumerate()
            {
                proposed["variables"][index]["values"] = json!([values["values"][indices[basis][index]]]);
            }
            proposed["variables"][axis]["values"] = json!([quantity]);
            let review = CircuitSweepInput::parse(&proposed,document,circuit)?;
            let row = planned_circuit_row(&review,circuit,document,&model,0)?.0;
            if row["validation_status"] == "valid"
            {
                return Ok(json!({"status":"proposed","revision_id":document["revision_id"],"basis_ordinal":basis,
                    "neighbor_ordinal":neighbor_ordinal,"assessment_sha256":[first_hash,neighbor_hash],
                    "axis":{"kind":axes[axis]["kind"],"id":axes[axis]["id"]},"text":sweep_value_text(&quantity)?,
                    "unit":quantity["display_unit"],"specification":proposed}));
            }
        }
    }
    Ok(json!({"status":"no_distinct_valid_bracket"}))
}
