//! @brief 완료한 내부 전계에 기록된 실제 격자 구간에서 다음 국부 격자를 제안한다.

use super::{FieldQuery,Project,solver_conditions::rows};
use crate::{Error,Result,canonical_hash,solver::checked_pcb_mesh};
use serde::Serialize;
use serde_json::{Value,json};
use std::collections::BTreeMap;

pub(crate) const METHOD: &str = "result.field.refine";
pub(crate) const PROFILE: &str = "rfad.result-field-refinement/0.1";
const MAX_RULES: usize = 16;
const MIN_CELL_MM: f64 = 0.0001;
const AXES: [char;3] = ['x','y','z'];

#[derive(Serialize)]
struct Region
{
    axis: char,
    source_interval: usize,
    bounds_mm: [[f64;2];3],
    relative_change: f64,
    source_cell_mm: f64,
    target_cell_mm: f64,
}

impl Project
{
    /// @brief 원본과 결과 고정 참조를 검사하고 같은 설계의 다음 실배치 격자를 읽기 전용으로 투영한다.
    pub(crate) fn field_refinement(&self, input: &Value) -> Result<Value>
    {
        let fields = ["source","pin","monitor_id","frequency_index","component","plane","roi",
            "threshold_fraction","max_rules","memory_limit_mib"];
        if !input.as_object().is_some_and(|object| object.len() == fields.len() && fields.iter().all(|key| object.contains_key(*key)))
        {
            return Err(Error::Schema("국부 재격자 제안에 고정 자료, 전계 단면 및 자원 기준이 필요합니다."));
        }
        let threshold = input["threshold_fraction"].as_f64().filter(|value| *value > 0.0 && *value <= 2.0)
            .ok_or(Error::Schema("전계 변화 기준은 0 초과 2 이하여야 합니다.").at_field("field_refinement"))?;
        let count = input["max_rules"].as_u64().filter(|value| (1..=MAX_RULES as u64).contains(value))
            .ok_or(Error::Schema("국부 격자 규칙 수는 최대 16개입니다.").at_field("field_refinement"))? as usize;
        let budget = input["memory_limit_mib"].as_u64().filter(|value| (128..=16384).contains(value))
            .ok_or(Error::Schema("격자 메모리 예산은 128~16384 MiB여야 합니다.").at_field("field_refinement"))?;
        if !matches!(input["monitor_id"].as_str(),Some("probe_electric" | "electric"))
        {
            return Err(Error::Unsupported("격자 보완에는 기록한 전기장 E 성분이 필요합니다.").at_field("monitor_id"));
        }
        let source = &input["source"];
        let pin = &input["pin"];
        let resolved = self.pinned_source(source,pin)?;
        let run = resolved.producer(source)?.ok_or(Error::MissingArtifact("고정 결과에 연결한 내부 전계가 없습니다."))?;
        let selection = json!({"monitor_id":input["monitor_id"],"frequency_index":input["frequency_index"],
            "component":input["component"],"plane":input["plane"],"roi":input["roi"],"stride":1});
        let page = self.solver_fields(run,FieldQuery::Page(&selection))?;
        let (_,plan) = self.sealed_pcb_result(run)?;
        let document = &plan["source_semantics"];
        let case = &plan["case"];
        let audit_sheet = plan["model_report"]["yee_connectivity_checked"] == true;
        let native = &case["settings"];
        let original = checked_pcb_mesh(document,native,audit_sheet)?;
        if case["native"]["mesh_mm"] != json!(original)
        {
            return Err(Error::Integrity("봉인 결과에 기록한 설계와 격자가 다시 투영한 격자와 다릅니다.").at_field("source"));
        }
        let mut settings = super::solver_conditions::recorded_settings(case).clone();
        let internal = !case["public_settings"].is_object();
        let former = if internal {&settings["auto_mesh"]["local_mesh"]} else {&settings["local_mesh"]};
        let mut rules = rows(former).to_vec();
        let bounds: [[f64;2];3] = serde_json::from_value(case["projection"]["auto_mesh"]["physical_board_bounds_mm"].clone())
            .map_err(|_| Error::Unsupported("현재 국부 재격자는 실제 모델 범위를 보존한 자동 격자에서 지원합니다."))?;
        let mut candidates = cells(&page,&original,bounds,threshold)?;
        let points = original.iter().map(Vec::len).product::<usize>();
        let source_hash = canonical_hash(document)?;
        let mut result = json!({"profile":PROFILE,"source":source,"pin":pin,"source_ref":page["source_ref"],
            "project_id":document["project_id"],"revision_id":document["revision_id"],"source_hash":source_hash,
            "selection":selection,"threshold_fraction":threshold,"memory_limit_mib":budget,
            "source_mesh_sha256":mesh_hash(&original)?,"eligible_intervals":candidates.len(),
            "source_grid_points":points,"physics_validated":false});
        let empty = if candidates.is_empty() {"no_eligible_change"} else {"rule_limit"};
        candidates.truncate(count.min(MAX_RULES.saturating_sub(rules.len())));
        if candidates.is_empty()
        {
            result["status"] = json!(empty);
            result["added_rules"] = json!([]);
            return Ok(result);
        }
        let frequency = input["frequency_index"].as_u64().ok_or(Error::Integrity("전계 표본의 주파수 인덱스가 없습니다."))?;
        let additions: Vec<_> = candidates.iter().map(|item| {
            json!({"kind":"gap","name":format!("전계 {} {} {}",frequency+1,item.axis,item.source_interval),
                "priority":100,"bounds_mm":item.bounds_mm,"max_cell_mm":{(item.axis.to_string()):item.target_cell_mm}})
        }).collect();
        rules.extend(additions.iter().cloned());
        if internal
        {
            settings["auto_mesh"]["local_mesh"] = json!(rules);
        }
        else
        {
            settings["local_mesh"] = json!(rules);
        }
        let projected = if internal {settings.clone()} else {super::solver_preview::native_settings(document,&settings)?};
        let next = checked_pcb_mesh(document,&projected,true)?;
        let new_points = next.iter().map(Vec::len).product::<usize>();
        let memory = 128*1024*1024 + new_points as u64*160;
        result["predicted_bytes"] = json!(memory);
        result["observations"] = json!(candidates);
        result["next_grid_points"] = json!(new_points);
        result["next_mesh_sha256"] = json!(mesh_hash(&next)?);
        let status = if memory > budget*1024*1024
        {
            "memory_limit"
        }
        else if new_points <= points
        {
            "unchanged_mesh"
        }
        else
        {
            result["settings"] = settings;
            "refined"
        };
        result["status"] = json!(status);
        result["added_rules"] = if status == "refined" {json!(additions)} else {json!([])};
        if crate::canonical_bytes(&result)?.len() > 256*1024
        {
            return Err(Error::Resource("국부 재격자 결과가 응답 상한을 초과했습니다."));
        }
        Ok(result)
    }
}

pub(super) fn mesh_hash(lines: &[Vec<f64>;3]) -> Result<String>
{
    canonical_hash(&json!({"x":lines[0],"y":lines[1],"z":lines[2]}))
}

fn cells(page: &Value, lines: &[Vec<f64>;3], bounds: [[f64;2];3], threshold: f64) -> Result<Vec<Region>>
{
    let raw: Vec<Vec<Option<[f64;2]>>> = serde_json::from_value(page["values_ri"].clone())?;
    let values = raw.into_iter().map(|row| row.into_iter().map(|value| {
        value.ok_or(Error::Geometry("전계 원문에 비유한 표본이 있습니다.").at_field("roi"))
    }).collect::<Result<Vec<_>>>()).collect::<Result<Vec<_>>>()?;
    let peak = values.iter().flatten().map(|[real,imag]| real.hypot(*imag)).fold(0.0,f64::max);
    if peak <= 0.
    {
        return Ok(Vec::new());
    }
    let axes = [axis(&page["u_axis"])?,axis(&page["v_axis"])?];
    let normal = axis(&page["selection"]["plane"]["normal_axis"])?;
    let normal_position = page["normal_position_mm"].as_f64().ok_or(Error::Integrity("원래 전계의 단면 위치가 없습니다."))?;
    let coordinates: [Vec<f64>;2] = [
        serde_json::from_value(page["u_coordinates_mm"].clone())?,
        serde_json::from_value(page["v_coordinates_mm"].clone())?,
    ];
    let upper: [usize;3] = std::array::from_fn(|axis| {
        predecessor(&lines[axis],bounds[axis][1],false).unwrap_or(usize::MAX)
    });
    let mut chosen = BTreeMap::<(usize,usize),Region>::new();
    for (v,row) in values.iter().enumerate()
    {
        for (u,value) in row.iter().enumerate()
        {
            for (dim,(next_u,next_v)) in [(u+1,v),(u,v+1)].into_iter().enumerate()
            {
                let Some(next) = values.get(next_v).and_then(|row| row.get(next_u)) else {continue;};
                let score = (next[0]-value[0]).hypot(next[1]-value[1])/peak;
                if score <= 0.0 || score < threshold
                {
                    continue;
                }
                let axis = axes[dim];
                let mut point = [0.;3];
                point[normal] = normal_position;
                point[axes[0]] = coordinates[0][u];
                point[axes[1]] = coordinates[1][v];
                let right = coordinates[dim][[next_u,next_v][dim]];
                if !inside(right,bounds[axis]) || (0..3).any(|axis| !inside(point[axis],bounds[axis]))
                {
                    continue;
                }
                let start = predecessor(&lines[axis],point[axis],true).unwrap_or(0);
                let end = lines[axis].partition_point(|node| *node < snap(&lines[axis],right)).min(lines[axis].len()-1);
                for interval in start..end
                {
                    let mut selected = [[0.;2];3];
                    for other in 0..3
                    {
                        let i = if other == axis {Some(interval)} else {
                            predecessor(&lines[other],point[other],true).map(|index| index.min(upper[other]))
                        };
                        if let Some(i) = i.filter(|index| *index < lines[other].len()-1)
                        {
                            selected[other] = [lines[other][i].max(bounds[other][0]),lines[other][i+1].min(bounds[other][1])];
                        }
                    }
                    if selected.iter().any(|[low,high]| high <= low || MIN_CELL_MM-(high-low) > roundoff(&[*low,*high,MIN_CELL_MM]))
                    {
                        continue;
                    }
                    let width = lines[axis][interval+1]-lines[axis][interval];
                    let target = (width*0.5*1e12).round_ties_even()/1e12;
                    if !(0.001..=5.0).contains(&target)
                    {
                        continue;
                    }
                    let key = (axis,interval);
                    if chosen.get(&key).is_none_or(|existing| existing.relative_change < score)
                    {
                        chosen.insert(key,Region {axis:AXES[axis],source_interval:interval,bounds_mm:selected,
                            relative_change:score,source_cell_mm:width,target_cell_mm:target});
                    }
                }
            }
        }
    }
    let mut result: Vec<_> = chosen.into_values().collect();
    result.sort_by(|a,b| b.relative_change.total_cmp(&a.relative_change)
        .then_with(|| a.axis.cmp(&b.axis)).then_with(|| a.source_interval.cmp(&b.source_interval)));
    Ok(result)
}

fn axis(raw: &Value) -> Result<usize>
{
    AXES.iter().position(|axis| *raw == json!(axis)).ok_or(Error::Integrity("보존 전계에 실제 격자 축이 없습니다."))
}

fn roundoff(values: &[f64]) -> f64
{
    (4.*values.iter().map(|value| value.abs().next_up()-value.abs()).fold(0.,f64::max)).min(1e-9)
}

fn inside(value: f64,[lo,hi]: [f64;2]) -> bool
{
    (value >= lo || (lo-value).abs() <= roundoff(&[lo,value]))
        && (value <= hi || (hi-value).abs() <= roundoff(&[hi,value]))
}

fn snap(lines: &[f64], value: f64) -> f64
{
    let position = lines.partition_point(|line| *line < value);
    lines[position.saturating_sub(1)..(position+1).min(lines.len())].iter()
        .min_by(|a,b| (*a-value).abs().total_cmp(&(*b-value).abs()))
        .copied().filter(|line| (*line-value).abs() <= roundoff(&[*line,value])).unwrap_or(value)
}

fn predecessor(lines: &[f64], value: f64, inclusive: bool) -> Option<usize>
{
    let value = snap(lines,value);
    lines.partition_point(|line| *line < value || (inclusive && *line == value)).checked_sub(1)
}
