//! @brief 외부 회로와 분리된 PCB 설정 후보를 저장 없이 순서대로 검토한다.

use super::*;
use super::circuit_preview::{PAGE_SIZE, physical_model};
use super::numerical_settings::{self, SettingsError};
use super::target_checks::TargetChecks;
use super::preview_input::{MAX_CANDIDATES, SweepInput, axis_quantity, fields, range_values};
use crate::project::network_import::sweep_value_text;
use crate::solver::native_runtime_identity;

/// @brief 봉인한 개정과 정규화 축으로 후보 값, 설정 원문, 목표 판정을 다시 구성한다.
pub(super) struct NumericalCandidates
{
    pub input: SweepInput,
    physical: Value,
    constraints: TargetChecks,
    project: Uuid,
    base_hash: String,
    specification_hash: String,
}

impl NumericalCandidates
{
    pub(super) fn parse(source: &Value, raw: &Value) -> Result<Self>
    {
        if !raw["network"].is_null()
        {
            return Err(Error::Unsupported("EM 설계/수치 연구에는 외부 회로를 섞을 수 없습니다."));
        }
        let input = SweepInput::from_parts(raw,source,|| {
            Ok((axes(&raw["variables"])?,numerical_settings::normalize(&raw["settings"],&raw["settings_inputs"])?))
        })?;
        Ok(Self {physical:physical_model(source)?,
            constraints:TargetChecks::inspect(source,&input.normalized["target_ids"])?,
            project:super::preview_input::identity(&source["project_id"])?,
            base_hash:canonical_hash(source)?,specification_hash:canonical_hash(&input.normalized)?,input})
    }

    pub(super) fn row(&self, ordinal: usize) -> Result<Value>
    {
        self.candidate(ordinal).map(|(row,_)| row)
    }

    /// @brief 후보의 공개 행과 계획이 소비할 원래 설정을 함께 반환한다.
    pub(super) fn candidate(&self, ordinal: usize) -> Result<(Value,Value)>
    {
        let (mut row,settings) = candidate(&self.input,&self.physical,ordinal)?;
        if row["validation_status"] == "valid"
        {
            let digest = canonical_hash(&json!({"base_hash":self.base_hash,"specification_hash":self.specification_hash,"ordinal":ordinal}))?;
            let namespace = format!("sweep:{digest}");
            let revision = Uuid::new_v5(&self.project,namespace.as_bytes());
            let diagnostics = self.constraints.diagnostics(revision)?;
            if diagnostics.iter().any(|finding| finding["severity"] == "blocking")
            {
                row["validation_status"] = json!("invalid");
                row["evaluation_key"] = Value::Null;
            }
            row["diagnostics"] = json!(diagnostics);
        }
        Ok((row,settings))
    }
}

impl Project
{
    /// @brief 원본, 수치 설정, 계산 원문과 현재 구성한 런타임을 함께 검토한다.
    pub(super) fn prepare_numerical_sweep(&self, source: Value, raw: &Value, executable: Option<&Path>) -> Result<PreparedSweep>
    {
        let candidates = NumericalCandidates::parse(&source,raw)?;
        let input = &candidates.input;
        let mut first_page = Vec::new();
        let mut reasons: Vec<Value> = Vec::new();
        let mut keys = BTreeMap::new();
        let (mut valid,mut invalid,mut unsupported,mut duplicates) = (0,0,0,0);
        for ordinal in 0..input.count
        {
            let mut row = candidates.row(ordinal)?;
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
                let diagnostic = &row["diagnostics"][0];
                let code = &diagnostic["code"];
                if let Some(summary) = reasons.iter_mut().find(|summary| summary["code"] == *code)
                {
                    summary["count"] = json!(summary["count"].as_u64().expect("같은 진단 건수") + 1);
                }
                else
                {
                    reasons.push(json!({"code":code,"count":1,"first_ordinal":ordinal,"message":diagnostic["message_ko"]}));
                }
            }
            if ordinal < PAGE_SIZE
            {
                first_page.push(row);
            }
        }
        let engine = numerical_engine();
        let radiation = input.normalized["settings"]["radiation"].is_object();
        let runtime = executable.map(|path| native_runtime_identity(path,radiation)).transpose()?.unwrap_or(Value::Null);
        let fingerprint = canonical_hash(&json!({"profile":DESIGN_SWEEP_PROFILE,"base":candidates.base_hash,
            "input":raw,"normalized":input.normalized,"network":null,"runtime_identity":runtime,"engine_identity":engine}))?;
        let native_count = keys.len();
        let native_limit = input.normalized["budget"]["max_native_solves"].as_u64().expect("검사한 해석 예산");
        let warning = json!({"code":"W_NOT_EVALUATED","severity":"warning",
            "message_ko":"수치 설정과 선택 목표의 공간·매개변수 한계를 검사했습니다. 도체 연결, 제조 규칙, 격자 생성과 실행은 미평가입니다.",
            "entity_ids":[],"field_paths":["settings","geometry"],"details":{},"suggested_actions":[],"recoverable":true});
        let review = bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"project_id":self.id(),"revision_id":source["revision_id"],"review_hash":fingerprint,
            "can_create":true,"candidate_count":input.count,"counts":{"total":input.count,"valid":valid,"invalid":invalid,
                "unsupported":unsupported,"duplicates":duplicates},"candidates":first_page,"reason_counts":reasons,
            "next_offset":(input.count > PAGE_SIZE).then_some(PAGE_SIZE),"diagnostics":[warning],
            "budget_estimate":{"kind":"candidate_count_only_plans_checked_lazily","native_solves":native_count,
                "native_budget_insufficient":native_count as u64 > native_limit,"ram_bytes":null,"disk_bytes":null,
                "note":"실행 직전 후보별 실제 계획의 자원 추정치를 검사합니다. 전체 RAM/디스크 사용량 예측은 미확립입니다."},
            "source_preserved":true,"physical_validation":"not_established"}))?;
        Ok(PreparedSweep {review,document:source,specification:candidates.input.normalized,network:Value::Null,engine,runtime,grid_inputs:None})
    }
}

/// @brief 후보 검토와 실행에서 실제 소비하는 계산 원문의 지문을 고정한다.
pub(super) fn numerical_engine() -> Value
{
    json!({"profile":"tracewave.numerical-sweep-preview/0.1","sources":{
            "numerical_preview.rs":sha256(include_bytes!("numerical_preview.rs")),
            "numerical_settings.rs":sha256(include_bytes!("numerical_settings.rs")),
            "native_execution.rs":sha256(include_bytes!("native_execution.rs")),
            "solver_jobs.rs":sha256(include_bytes!("../solver_jobs.rs")),
            "plans.rs":sha256(include_bytes!("../../solver/plans.rs")),
            "solver.rs":sha256(include_bytes!("../../solver.rs")),
            "study_specification.rs":sha256(include_bytes!("../study/specification.rs")),
            "target_checks.rs":sha256(include_bytes!("target_checks.rs")),
            "parameter_bounds.rs":sha256(include_bytes!("../design_validation/declared/parameter_bounds.rs")),
            "board_limits.rs":sha256(include_bytes!("../design_validation/board_limits.rs")),
            "target_constraints.rs":sha256(include_bytes!("../design_edit/target.rs")),
            "physical_view.rs":sha256(include_bytes!("../../physical_setup/view.rs")),
            "preview_input.rs":sha256(include_bytes!("preview_input.rs")),
            "circuit_preview.rs":sha256(include_bytes!("circuit_preview.rs")),
            "design_sweep.rs":sha256(include_bytes!("../design_sweep.rs"))}})
}

fn axes(input: &Value) -> Result<Vec<Value>>
{
    let rows = input.as_array().filter(|rows| (1..=8).contains(&rows.len()))
        .ok_or(Error::Resource("스윕 축은 1~8개여야 합니다."))?;
    let mut seen = BTreeSet::new();
    rows.iter().map(|row| {
        if !fields(row,&["kind","id","dimension","values"],&[]) && !fields(row,&["kind","id","dimension","range"],&[])
        {
            return Err(Error::Schema("축에는 값 목록 또는 범위 중 하나만 필요합니다."));
        }
        if row["kind"] != "solver_setting"
        {
            return Err(Error::Unsupported("연구 종류에 맞지 않는 축을 섞을 수 없습니다."));
        }
        let field = numerical_settings::descriptor(&row["id"])?;
        if row["dimension"] != field.dimension
        {
            return Err(Error::Unit("축과 원본 필드의 차원이 다릅니다."));
        }
        if !seen.insert(field.id)
        {
            return Err(Error::Conflict("같은 종류와 ID의 축을 중복 지정할 수 없습니다."));
        }
        let values = if let Some(range) = row.get("range")
        {
            range_values(range,field.dimension)?
        }
        else
        {
            row["values"].as_array().filter(|values| (1..=MAX_CANDIDATES).contains(&values.len()))
                .ok_or(Error::Resource("축의 값 목록은 1~128개여야 합니다."))?
                .iter().map(|value| axis_quantity(value,field.dimension)).collect::<Result<_>>()?
        };
        Ok(json!({"kind":"solver_setting","id":field.id,"dimension":field.dimension,"values":values}))
    }).collect()
}

fn candidate(input: &SweepInput, physical: &Value, ordinal: usize) -> Result<(Value,Value)>
{
    let mut settings = input.normalized["settings"].clone();
    let indices = input.indices(ordinal);
    let axes = input.normalized["variables"].as_array().expect("검사한 수치 축");
    let mut values = Vec::with_capacity(axes.len());
    let mut assignments = Ok(());
    for (axis,index) in axes.iter().zip(indices.iter().copied())
    {
        let field = numerical_settings::descriptor(&axis["id"])?;
        let value = &axis["values"][index];
        assignments = assignments.and_then(|()| numerical_settings::assign(&mut settings,field,value));
        values.push(json!({"kind":"solver_setting","id":field.id,"index":index,"value":value,
            "name":field.label,"unit":value["display_unit"],"text":sweep_value_text(value)?}));
    }
    let mut row = json!({"ordinal":ordinal,"indices":indices,"values":values,"evaluation_key":null,
        "validation_status":"valid","state":"planned","outcome":"not_evaluated","diagnostics":[],"attempts":[],"results":{}});
    if let Err(error) = assignments.and_then(|()| numerical_settings::validate(&settings))
    {
        let (status,diagnostic) = setting_diagnostic(error);
        row["validation_status"] = json!(status);
        row["diagnostics"] = json!([diagnostic]);
    }
    else
    {
        let key = canonical_hash(&json!({"profile":"rfad.sweep-evaluation/0.1","model":physical,
            "settings":numeric_key(&settings),"circuit":null,"network":null}))?;
        row["evaluation_key"] = json!(key);
    }
    Ok((row,settings))
}

pub(super) fn setting_diagnostic((error,field): SettingsError) -> (&'static str,Value)
{
    let message = error.to_string();
    let (code,message) = message.split_once(' ').expect("코드와 원인의 오류 형식");
    let status = match error
    {
        Error::Unsupported(_) | Error::Version(_) => "unsupported",
        _ => "invalid",
    };
    (status,json!({"code":code,"severity":"blocking","message_ko":message,"entity_ids":[],"field_paths":[],
        "details":{"field_path":field},"suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],
        "recoverable":true}))
}

/// @brief 표시 숫자의 정수/실수 차이를 물리 입력의 해시에서 제거한다.
pub(super) fn numeric_key(value: &Value) -> Value
{
    match value
    {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(items) => Value::Array(items.iter().map(numeric_key).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key,value)| (key.clone(),numeric_key(value))).collect()),
        _ => value.clone(),
    }
}
