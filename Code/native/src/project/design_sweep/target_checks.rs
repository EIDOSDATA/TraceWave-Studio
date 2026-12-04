//! @brief 고정한 수치 연구 원본에서 사용자가 명시한 목표의 공간과 매개변수 한계를 검사한다.

use super::*;
use crate::project::network_import::quantity::unit_scale;
use crate::physical_setup::{model, stack_review};

const BOARD_LIMITS: [(&str,&str);4] = [
    ("board_width_max","기판 X 최대 크기"),
    ("board_height_max","기판 Y 최대 크기"),
    ("board_diameter_max","원형 기판 최대 지름"),
    ("board_thickness_max","적층 전체 최대 두께"),
];
const MAX_ISSUES: usize = 128;

/// @brief 모든 수치 후보가 공유하는 목표 제약 검사를 원본에서 한 번 계산한다.
pub(super) struct TargetChecks
{
    issues: Vec<Value>,
    scope: Value,
}

impl TargetChecks
{
    pub(super) fn inspect(document: &Value, selected: &Value) -> Result<Self>
    {
        let mut selected: Vec<_> = selected.as_array().expect("검사한 목표 목록").to_vec();
        selected.sort_by(|a,b| a.as_str().cmp(&b.as_str()));
        let mut report = Self {issues:Vec::new(),
            scope:json!({"inclusion":"em","target_ids":selected,"manufacturing_profile_id":null})};
        let mut targets = document["targets"].as_array().expect("검사한 프로젝트 목표 목록").iter()
            .filter(|row| selected.contains(&row["id"]) && row["constraints"].is_object()).peekable();
        if targets.peek().is_none()
        {
            return Ok(report);
        }
        let sizes = board_sizes(document)?;
        for target in targets
        {
            let criteria = &target["constraints"];
            let id = target["id"].as_str().ok_or(Error::Integrity("선택 목표의 ID가 없습니다."))?;
            let base = format!("targets.{id}.constraints");
            for ((rule,label),size) in BOARD_LIMITS.into_iter().zip(sizes)
            {
                let details = json!({"label":label,"target_revision":target["revision_id"]});
                let mut row = issue(rule,json!([id]),json!([format!("{base}.{rule}")]),"mm",size,details);
                bounded_issue(&mut row,&criteria[rule],true,|value| value * 1000.);
                report.add(row);
            }
            let bounds = criteria["parameter_bounds"].as_array().ok_or(Error::Integrity("매개변수 범위 목록이 다릅니다."))?;
            for bound in bounds
            {
                let key = bound["parameter_id"].as_str().ok_or(Error::Integrity("매개변수 참조 ID가 없습니다."))?;
                let quantity = document["parameters"].get(key).and_then(|row| row.get("quantity"))
                    .ok_or(Error::Integrity("제약이 참조한 매개변수가 없습니다."))?;
                let dimension = quantity["dimension"].as_str().ok_or(Error::Integrity("범위 수량의 차원이 없습니다."))?;
                let unit = if dimension == "length"
                {
                    "mm"
                }
                else
                {
                    quantity["display_unit"].as_str().ok_or(Error::Integrity("범위 수량의 표시 단위가 없습니다."))?
                };
                let scale = unit_scale(unit,dimension).ok_or(Error::Integrity("범위 수량의 단위가 유효하지 않습니다."))?;
                let measured = quantity["value_si"].as_f64().map(|value| value / scale).filter(|value| value.is_finite());
                let objects = json!([id,key]);
                let path = format!("parameters.{key}");
                for (rule,field,maximum) in [("parameter_minimum","minimum",false),("parameter_maximum","maximum",true)]
                {
                    let mut row = issue(rule,objects.clone(),json!([format!("{base}.parameter_bounds"),path]),unit,measured,json!({}));
                    bounded_issue(&mut row,&bound[field],maximum,|value| {
                        if unit == "mm"
                        {
                            value * 1000.
                        }
                        else
                        {
                            value / scale
                        }
                    });
                    report.add(row);
                }
                if bound["integer"] == true && measured.is_none_or(|value| value.fract() != 0.)
                {
                    let mut row = issue("parameter_integer",objects,json!([path]),"1",measured,json!({}));
                    row["status"] = json!(match measured
                    {
                        Some(_) => "failed",
                        None => "not_evaluated",
                    });
                    row["message"] = json!("무차원 정수 제약을 검사합니다.");
                    row["source_refs"] = bound["source_refs"].clone();
                    report.add(row);
                }
            }
        }
        Ok(report)
    }

    fn add(&mut self, row: Value)
    {
        if row["status"] == "passed" || row["status"] == "not_applicable"
        {
            return;
        }
        if self.issues.len() < MAX_ISSUES
        {
            self.issues.push(row);
        }
        else if row["status"] == "failed"
            && let Some(index) = self.issues.iter().position(|value| value["status"] == "not_evaluated")
        {
            self.issues[index] = row;
        }
    }

    /// @brief 후보의 파생 개정과 검사 범위에서 공개 호환 진단 ID를 계산한다.
    pub(super) fn diagnostics(&self, revision: Uuid) -> Result<Vec<Value>>
    {
        let mut blocking = Vec::new();
        let mut warnings = Vec::new();
        for finding in &self.issues
        {
            let mut envelope = finding.clone();
            envelope["revision"] = json!(revision);
            envelope["scope"] = self.scope.clone();
            let mut details = finding.clone();
            details["id"] = json!(canonical_hash(&envelope)?);
            let failed = finding["status"] == "failed";
            let (target,code,severity,actions) = if failed
            {
                (&mut blocking,"E_DESIGN_CONSTRAINT","blocking",json!(["제약/연결/DRC에서 현재 개정을 다시 검사하십시오."]))
            }
            else
            {
                (&mut warnings,"W_NOT_EVALUATED","warning",json!([]))
            };
            details["severity"] = json!(severity);
            target.push(json!({"code":code,"severity":severity,"message_ko":finding["message"],"entity_ids":finding["object_ids"],
                "field_paths":finding["field_paths"],"details":details,"suggested_actions":actions,"recoverable":true}));
        }
        blocking.append(&mut warnings);
        Ok(blocking)
    }
}

fn issue(rule: &str, objects: Value, paths: Value, unit: &str, measured: Option<f64>, details: Value) -> Value
{
    json!({"rule":rule,"object_ids":objects,"field_paths":paths,"measured":measured,"limit":null,
        "unit":unit,"source_refs":[],"location_mm":null,"details":details})
}

fn bounded_issue(row: &mut Value, raw: &Value, maximum: bool, convert: impl FnOnce(f64) -> f64)
{
    let limit = raw["value_si"].as_f64().map(convert).filter(|value| value.is_finite());
    let (status,message) = if raw["status"] == "not_applicable"
    {
        ("not_applicable","명시적으로 적용하지 않는 제약입니다.")
    }
    else if let Some((actual,limit)) = row["measured"].as_f64().zip(limit)
    {
        if (maximum && actual <= limit) || (!maximum && actual >= limit)
        {
            ("passed","선언한 한계를 만족합니다.")
        }
        else
        {
            ("failed","선언한 강제 한계를 위반합니다.")
        }
    }
    else
    {
        ("not_evaluated","필요한 한계 또는 측정 치수가 미정/미지원입니다.")
    };
    row["status"] = json!(status);
    row["message"] = json!(message);
    row["limit"] = json!(limit);
    row["source_refs"] = raw["source_refs"].clone();
}

fn board_sizes(document: &Value) -> Result<[Option<f64>;4]>
{
    let outline = &document["board"]["outline"];
    let length = |raw: &Value| {
        let quantity = if let Some(key) = raw["parameter_id"].as_str()
        {
            &document["parameters"][key]["quantity"]
        }
        else
        {
            raw
        };
        if quantity["dimension"] != "length"
        {
            return None;
        }
        quantity["value_si"].as_f64().map(|value| value / 1e-3).filter(|value| value.abs() <= 1e6)
    };
    let [width,height,diameter] = if outline["kind"] == "circle"
    {
        [length(&outline["radius"]).map(|radius| radius * 2.);3]
    }
    else
    {
        [length(&outline["width"]),length(&outline["height"]),None]
    };
    let layers = document["stackup"].as_array().ok_or(Error::Integrity("적층 목록이 없습니다."))?;
    let heights: Option<Vec<_>> = layers.iter().map(|layer| {
        length(&layer["z_min"]).zip(length(&layer["thickness"])).map(|(z,thickness)| (z,z+thickness))
    }).collect();
    let setup = model(document)?;
    let thickness = match heights.filter(|rows| !rows.is_empty())
    {
        Some(rows) if setup["surfaces"].as_array().is_some_and(Vec::is_empty) =>
        {
            let minimum = rows.iter().map(|row| row.0).fold(f64::INFINITY,f64::min);
            let maximum = rows.iter().map(|row| row.1).fold(f64::NEG_INFINITY,f64::max);
            Some(maximum - minimum)
        }
        Some(_) => stack_review(document,&setup)?["full_extent_si"].as_f64().map(|value| value * 1000.),
        None => None,
    };
    Ok([width,height,diameter,thickness])
}
