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
    pub(super) fn preview_grid_sweep(&self, source: &Value, raw: &Value, executable: Option<&Path>) -> Result<Value>
    {
        super::preview_input::validate_contract(raw)?;
        if !raw["network"].is_null()
        {
            return Err(Error::Unsupported("EM 설계/수치 연구에는 외부 회로를 섞을 수 없습니다."));
        }
        let graph = ParameterGraph::parse(&source["parameters"]).map_err(ExpressionProblem::into_error)?;
        let input = SweepInput::from_parts(raw,source,|| {
            Ok((axes(source,&raw["variables"])?,numerical_settings::normalize(&raw["settings"],&raw["settings_inputs"])?))
        })?;
        let base = canonical_hash(source)?;
        let spec = canonical_hash(&input.normalized)?;
        let mut first_page = Vec::new();
        let mut keys = BTreeMap::new();
        let mut reasons: Vec<Value> = Vec::new();
        let (mut valid,mut invalid,mut unsupported,mut duplicates) = (0,0,0,0);
        for ordinal in 0..input.count
        {
            let seed = canonical_hash(&json!({"base_hash":base,"specification_hash":spec,"ordinal":ordinal}))?;
            let revision = Uuid::new_v5(&self.id(),format!("sweep:{seed}").as_bytes());
            let mut row = candidate(source,&input,&graph,ordinal,revision)?;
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
        let engine = json!({"profile":"tracewave.parameter-sweep-preview/0.1","sources":{
            "grid_preview.rs":sha256(include_bytes!("grid_preview.rs")),
            "expression.rs":sha256(include_bytes!("expression.rs")),
            "graph.rs":sha256(include_bytes!("expression/graph.rs")),
            "parser.rs":sha256(include_bytes!("expression/parser.rs")),
            "preview_input.rs":sha256(include_bytes!("preview_input.rs")),
            "numerical_settings.rs":sha256(include_bytes!("numerical_settings.rs")),
            "target_checks.rs":sha256(include_bytes!("target_checks.rs")),
            "circuit_preview.rs":sha256(include_bytes!("circuit_preview.rs"))}});
        let radiation = input.normalized["settings"]["radiation"].is_object();
        let runtime = executable.map(|path| native_runtime_identity(path,radiation)).transpose()?.unwrap_or(Value::Null);
        let fingerprint = canonical_hash(&json!({"profile":DESIGN_SWEEP_PROFILE,"base":base,"input":raw,
            "normalized":input.normalized,"network":null,"runtime_identity":runtime,"engine_identity":engine}))?;
        let solves = keys.len();
        let limit = input.normalized["budget"]["max_native_solves"].as_u64().expect("검사한 해석 예산");
        let warning = json!({"code":"W_NOT_EVALUATED","severity":"warning",
            "message_ko":"설계 변수, 종속 표현식과 선택 목표의 한계를 검토했습니다. 형상 DRC와 네이티브 실행은 미평가입니다.",
            "entity_ids":[],"field_paths":["geometry","settings"],"details":{},"suggested_actions":[],"recoverable":true});
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"project_id":self.id(),"revision_id":source["revision_id"],"review_hash":fingerprint,
            "can_create":false,"candidate_count":input.count,"counts":{"total":input.count,"valid":valid,"invalid":invalid,
                "unsupported":unsupported,"duplicates":duplicates},"candidates":first_page,"reason_counts":reasons,
            "next_offset":(input.count > PAGE_SIZE).then_some(PAGE_SIZE),"diagnostics":[warning],
            "budget_estimate":{"kind":"candidate_count_only_plans_checked_lazily","native_solves":solves,
                "native_budget_insufficient":solves as u64 > limit,"ram_bytes":null,"disk_bytes":null,
                "note":"실행 직전 후보별 실제 계획의 자원 추정치를 검사합니다. 전체 RAM/디스크 사용량 예측은 미확립입니다."},
            "source_preserved":true,"physical_validation":"not_established"}))
    }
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

fn candidate(source: &Value, input: &SweepInput, graph: &ParameterGraph, ordinal: usize, revision: Uuid) -> Result<Value>
{
    let indices = input.indices(ordinal);
    let axes = input.normalized["variables"].as_array().expect("검사한 설계 변수 축");
    let mut document = source.clone();
    let mut values = Vec::with_capacity(axes.len());
    for (axis,index) in axes.iter().zip(indices.iter().copied())
    {
        let key = axis["id"].as_str().expect("검사한 설계 변수 ID");
        let value = &axis["values"][index];
        let name = &source["parameters"][key]["name"];
        document["parameters"][key]["quantity"] = value.clone();
        values.push(json!({"kind":"parameter","id":key,"index":index,"value":value,"name":name,
            "unit":value["display_unit"],"text":sweep_value_text(value)?}));
    }
    let mut row = json!({"ordinal":ordinal,"indices":indices,"values":values,"evaluation_key":null,
        "validation_status":"valid","state":"planned","outcome":"not_evaluated","diagnostics":[],"attempts":[],"results":{}});
    if let Err(problem) = graph.recalculate(&mut document["parameters"])
    {
        let error = problem.diagnostic();
        row["validation_status"] = json!(match error["code"].as_str()
        {
            Some("E_VERSION" | "E_UNSUPPORTED") => "unsupported",
            _ => "invalid",
        });
        row["diagnostics"] = json!([error]);
        return Ok(row);
    }
    let settings = &input.normalized["settings"];
    if let Err(error) = numerical_settings::validate(settings)
    {
        let (status,finding) = setting_diagnostic(error);
        row["validation_status"] = json!(status);
        row["diagnostics"] = json!([finding]);
        return Ok(row);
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
    Ok(row)
}
