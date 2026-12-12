//! @brief 봉인한 개정의 리터럴과 표현식에서 독립 설계 후보를 읽기 전용으로 평가한다.

use super::*;
use super::circuit_preview::{PAGE_SIZE, physical_model};
use super::expression::{ExpressionProblem, ParameterGraph};
use super::numerical_preview::{numeric_key, setting_diagnostic};
use super::numerical_settings;
use super::preview_input::{MAX_CANDIDATES, SweepInput, axis_quantity, fields, identity, range_values};
use super::target_checks::TargetChecks;
use crate::project::network_import::sweep_value_text;
use crate::solver::native_runtime_identity;

impl Project
{
    /// @brief 모든 리터럴을 먼저 적용하고 파생 결과를 계산한 뒤 첫 후보 페이지를 반환한다.
    pub(super) fn prepare_grid_sweep(&self, source: Value, raw: &Value, executable: Option<&Path>) -> Result<PreparedSweep>
    {
        if !raw["network"].is_null()
        {
            return Err(Error::Unsupported("EM 설계/수치 연구에는 외부 회로를 섞을 수 없습니다."));
        }
        let graph = ParameterGraph::parse(&source["parameters"]).map_err(ExpressionProblem::into_error)?;
        let input = grid_specification(&source,raw)?;
        let base = canonical_hash(&source)?;
        let spec = canonical_hash(&input.normalized)?;
        let mut first_page = Vec::new();
        let mut grid_inputs = Vec::with_capacity(input.count);
        let mut keys = BTreeMap::new();
        let mut reasons: Vec<Value> = Vec::new();
        let (mut valid,mut invalid,mut unsupported,mut duplicates) = (0,0,0,0);
        for ordinal in 0..input.count
        {
            let seed = canonical_hash(&json!({"base_hash":base,"specification_hash":spec,"ordinal":ordinal}))?;
            let revision = Uuid::new_v5(&self.id(),format!("sweep:{seed}").as_bytes());
            let (mut row,derived) = candidate(&source,&input,&graph,ordinal,revision)?;
            let sealed = json!({"ordinal":ordinal,"row":{"validation_status":row["validation_status"],
                "diagnostics":row["diagnostics"],"evaluation_key":row["evaluation_key"]},"derived":derived});
            grid_inputs.push(sealed);
            if let Some(key) = row["evaluation_key"].as_str()
            {
                valid += 1;
                let first = *keys.entry(key.to_owned()).or_insert(ordinal);
                if first != ordinal
                {
                    duplicates += 1;
                    row["duplicate_of"] = json!(first);
                }
            }
            else
            {
                if row["validation_status"] == "unsupported"
                {
                    unsupported += 1;
                }
                else
                {
                    invalid += 1;
                }
                let finding = &row["diagnostics"][0];
                let code = &finding["code"];
                if let Some(summary) = reasons.iter_mut().find(|summary| summary["code"] == *code)
                {
                    summary["count"] = json!(summary["count"].as_u64().expect("같은 진단 건수") + 1);
                }
                else
                {
                    reasons.push(json!({"code":code,"count":1,"first_ordinal":ordinal,"message":finding["message_ko"]}));
                }
            }
            if ordinal < PAGE_SIZE
            {
                first_page.push(row);
            }
        }
        let engine = grid_engine();
        let radiation = input.normalized["settings"]["radiation"].is_object();
        let runtime = executable.map(|path| native_runtime_identity(path,radiation)).transpose()?.unwrap_or(Value::Null);
        let fingerprint = canonical_hash(&json!({"profile":DESIGN_SWEEP_PROFILE,"base":base,"input":raw,
            "normalized":input.normalized,"network":null,"runtime_identity":runtime,"engine_identity":engine,"candidate_inputs":canonical_hash(&json!(grid_inputs))?}))?;
        let solves = keys.len();
        let limit = input.normalized["budget"]["max_native_solves"].as_u64().expect("검사한 해석 예산");
        let warning = json!({"code":"W_NOT_EVALUATED","severity":"warning",
            "message_ko":"설계 변수, 종속 표현식과 선택 목표의 한계를 검토했습니다. 형상 DRC와 네이티브 실행은 미평가입니다.",
            "entity_ids":[],"field_paths":["geometry","settings"],"details":{},"suggested_actions":[],"recoverable":true});
        let review = bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"project_id":self.id(),"revision_id":source["revision_id"],"review_hash":fingerprint,
            "can_create":true,"candidate_count":input.count,"counts":{"total":input.count,"valid":valid,"invalid":invalid,
                "unsupported":unsupported,"duplicates":duplicates},"candidates":first_page,"reason_counts":reasons,
            "next_offset":(input.count > PAGE_SIZE).then_some(PAGE_SIZE),"diagnostics":[warning],
            "budget_estimate":{"kind":"candidate_count_only_plans_checked_lazily","native_solves":solves,
                "native_budget_insufficient":solves as u64 > limit,"ram_bytes":null,"disk_bytes":null,
                "note":"실행 직전 후보별 실제 계획의 자원 추정치를 검사합니다. 전체 RAM/디스크 사용량 예측은 미확립입니다."},
            "source_preserved":true,"physical_validation":"not_established"}))?;
        Ok(PreparedSweep {review,document:source,specification:input.normalized,network:Value::Null,engine,runtime,grid_inputs:Some(grid_inputs)})
    }
}

/// @brief 파생 설계의 개정·표현식과 해석 작업이 공통으로 사용하는 원문을 고정한다.
pub(super) fn grid_engine() -> Value
{
    json!({"profile":"tracewave.parameter-sweep-preview/0.1","sources":{
            "grid_preview.rs":sha256(include_bytes!("grid_preview.rs")),
            "grid_execution.rs":sha256(include_bytes!("grid_execution.rs")),
            "native_execution.rs":sha256(include_bytes!("native_execution.rs")),
            "native_solver_task.rs":sha256(include_bytes!("../../solver/task.rs")),
            "native_solver_plans.rs":sha256(include_bytes!("../../solver/plans.rs")),
            "solver_jobs.rs":sha256(include_bytes!("../solver_jobs.rs")),
            "expression.rs":sha256(include_bytes!("expression.rs")),
            "graph.rs":sha256(include_bytes!("expression/graph.rs")),
            "parser.rs":sha256(include_bytes!("expression/parser.rs")),
            "preview_input.rs":sha256(include_bytes!("preview_input.rs")),
            "numerical_settings.rs":sha256(include_bytes!("numerical_settings.rs")),
            "target_checks.rs":sha256(include_bytes!("target_checks.rs")),
            "parameter_bounds.rs":sha256(include_bytes!("../design_validation/declared/parameter_bounds.rs")),
            "board_limits.rs":sha256(include_bytes!("../design_validation/board_limits.rs")),
            "target_constraints.rs":sha256(include_bytes!("../design_edit/target.rs")),
            "circuit_preview.rs":sha256(include_bytes!("circuit_preview.rs"))}})
}

/// @brief 저장 시 정규화한 리터럴 축과 순서·예산을 조회에서 재사용한다.
pub(super) fn grid_specification(source: &Value, raw: &Value) -> Result<SweepInput>
{
    SweepInput::from_parts(raw,source,|| {
        Ok((axes(source,&raw["variables"])?,numerical_settings::normalize(&raw["settings"],&raw["settings_inputs"])?))
    })
}

/// @brief 봉인한 후보 판정과 원래 수량의 표시 행을 계산 없이 재구성한다.
pub(super) fn saved_grid_row(source: &Value, input: &SweepInput, ordinal: usize, sealed: &Value) -> Result<Value>
{
    let mut row = grid_row(source,input,ordinal)?;
    if sealed["row"]["validation_status"] == "valid"
    {
        reconstructed_grid_source(source,&sealed["derived"])?;
    }
    for key in ["validation_status","diagnostics","evaluation_key"]
    {
        row[key] = sealed["row"][key].clone();
    }
    Ok(row)
}

/// @brief 종속 계산 엔진을 호출하지 않고 봉인한 수정 수량으로 파생 개정을 복원한다.
pub(super) fn reconstructed_grid_source(source: &Value, derived: &Value) -> Result<Value>
{
    if !fields(derived,&["revision_id","content_hash","quantity_overrides"],&[])
    {
        return Err(Error::Integrity("파생 설계 후보의 개정과 수정 수량이 없습니다."));
    }
    let revision = identity(&derived["revision_id"])?;
    let overrides = derived["quantity_overrides"].as_object().ok_or(Error::Integrity("파생 후보의 수정 수량 목록이 다릅니다."))?;
    let mut candidate = source.clone();
    candidate["revision_id"] = json!(revision);
    candidate["parent_revision_ids"] = json!([source["revision_id"]]);
    for (id,quantity) in overrides
    {
        let old = source["parameters"].get(id).ok_or(Error::Integrity("파생 수량의 기준 매개변수가 없습니다."))?;
        let dimension = old["quantity"]["dimension"].as_str().ok_or(Error::Integrity("파생 수량의 기준 차원이 없습니다."))?;
        if axis_quantity(quantity,dimension)? != *quantity
        {
            return Err(Error::Integrity("파생 후보의 봉인 수량이 정규 형식과 다릅니다."));
        }
        candidate["parameters"][id]["quantity"] = quantity.clone();
    }
    if derived["content_hash"] != canonical_hash(&candidate)?
    {
        return Err(Error::Integrity("봉인한 설계 후보의 파생 개정 해시가 다릅니다."));
    }
    Ok(candidate)
}

fn axes(source: &Value, input: &Value) -> Result<Vec<Value>>
{
    let rows = input.as_array().filter(|rows| (1..=8).contains(&rows.len()))
        .ok_or(Error::Resource("스윕 축은 1~8개여야 합니다."))?;
    let mut seen = BTreeSet::new();
    rows.iter().map(|row| {
        if !fields(row,&["kind","id","dimension","values"],&[]) && !fields(row,&["kind","id","dimension","range"],&[])
        {
            return Err(Error::Schema("축에는 값 목록 또는 범위 중 하나만 필요합니다."));
        }
        if row["kind"] != "parameter"
        {
            return Err(Error::Unsupported("연구 종류에 맞지 않는 축을 섞을 수 없습니다."));
        }
        let id = identity(&row["id"])?;
        let key = row["id"].as_str().expect("검사한 매개변수 UUID");
        let parameter = source["parameters"].get(key).ok_or(Error::Conflict("축 매개변수가 기준 원본에 없습니다."))?;
        if parameter.get("expression").is_some()
        {
            return Err(Error::Conflict("표현식 매개변수는 직접 스윕할 수 없습니다."));
        }
        let dimension = parameter["quantity"]["dimension"].as_str().ok_or(Error::Integrity("축 매개변수의 물리 차원이 없습니다."))?;
        if row["dimension"] != dimension
        {
            return Err(Error::Unit("축과 원본 필드의 차원이 다릅니다."));
        }
        if !seen.insert(id)
        {
            return Err(Error::Conflict("같은 종류와 ID의 축을 중복 지정할 수 없습니다."));
        }
        let values = if let Some(range) = row.get("range")
        {
            range_values(range,dimension)?
        }
        else
        {
            row["values"].as_array().filter(|values| (1..=MAX_CANDIDATES).contains(&values.len()))
                .ok_or(Error::Resource("축의 값 목록은 1~128개여야 합니다."))?.iter()
                .map(|value| axis_quantity(value,dimension)).collect::<Result<_>>()?
        };
        Ok(json!({"kind":"parameter","id":id,"dimension":dimension,"values":values}))
    }).collect()
}

fn grid_row(source: &Value, input: &SweepInput, ordinal: usize) -> Result<Value>
{
    let indices = input.indices(ordinal);
    let axes = input.normalized["variables"].as_array().expect("검사한 설계 변수 축");
    let mut values = Vec::with_capacity(axes.len());
    for (axis,index) in axes.iter().zip(indices.iter().copied())
    {
        let key = axis["id"].as_str().expect("검사한 설계 변수 ID");
        let value = &axis["values"][index];
        let name = &source["parameters"][key]["name"];
        values.push(json!({"kind":"parameter","id":key,"index":index,"value":value,"name":name,
            "unit":value["display_unit"],"text":sweep_value_text(value)?}));
    }
    Ok(json!({"ordinal":ordinal,"indices":indices,"values":values,"evaluation_key":null,
        "validation_status":"valid","state":"planned","outcome":"not_evaluated","diagnostics":[],"attempts":[],"results":{}}))
}

fn candidate(source: &Value, input: &SweepInput, graph: &ParameterGraph, ordinal: usize, revision: Uuid)
    -> Result<(Value,Option<Value>)>
{
    let mut row = grid_row(source,input,ordinal)?;
    let mut document = source.clone();
    for value in row["values"].as_array().expect("검사한 리터럴 후보 수량")
    {
        let key = value["id"].as_str().expect("검사한 설계 변수 ID");
        document["parameters"][key]["quantity"] = value["value"].clone();
    }
    if let Err(problem) = graph.recalculate(&mut document["parameters"])
    {
        let error = problem.diagnostic();
        row["validation_status"] = json!(match error["code"].as_str()
        {
            Some("E_VERSION" | "E_UNSUPPORTED") => "unsupported",
            _ => "invalid",
        });
        row["diagnostics"] = json!([error]);
        return Ok((row,None));
    }
    let settings = &input.normalized["settings"];
    if let Err(error) = numerical_settings::validate(settings)
    {
        let (status,finding) = setting_diagnostic(error);
        row["validation_status"] = json!(status);
        row["diagnostics"] = json!([finding]);
        return Ok((row,None));
    }
    document["revision_id"] = json!(revision);
    document["parent_revision_ids"] = json!([source["revision_id"]]);
    let checks = TargetChecks::inspect(&document,&input.normalized["target_ids"])?;
    let findings = checks.diagnostics(revision)?;
    if findings.iter().any(|finding| finding["severity"] == "blocking")
    {
        row["validation_status"] = json!("invalid");
    }
    else
    {
        row["evaluation_key"] = json!(canonical_hash(&json!({"profile":"rfad.sweep-evaluation/0.1",
            "model":physical_model(&document)?,"settings":numeric_key(settings),"circuit":null,"network":null}))?);
    }
    row["diagnostics"] = json!(findings);
    let derived = if row["validation_status"] == "valid"
    {
        let quantities: BTreeMap<_,_> = document["parameters"].as_object().expect("검사한 파생 매개변수 목록").iter()
            .filter_map(|(id,parameter)| {
                let quantity = &parameter["quantity"];
                (quantity != &source["parameters"][id]["quantity"]).then_some((id,quantity))
            }).collect();
        Some(json!({"revision_id":revision,"content_hash":canonical_hash(&document)?,"quantity_overrides":quantities}))
    }
    else
    {
        None
    };
    Ok((row,derived))
}
