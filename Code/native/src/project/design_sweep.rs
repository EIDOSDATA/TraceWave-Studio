//! @brief 명시 설계 스윕의 기준 개정과 독립적인 설계 변수·해석 조건을 읽는다.

mod circuit_preview;
mod numerical_preview;
mod native_execution;
mod numerical_settings;
pub(super) use numerical_settings::validate_condition;
mod grid_preview;
mod grid_execution;
pub(super) mod expression;
pub use expression::check_expression_baseline;
mod target_checks;
mod preview_input;
mod storage;
mod evidence;
mod selection;
pub(crate) use selection::{selection_archive_commands, validate_selection};
mod saved_views;
mod execution;
mod export;
mod ranking;
mod tolerance;
mod process_samples;
mod suggestion;
mod refinement;
pub(crate) use process_samples::MAX_PROCESS_CSV_BYTES;
pub(super) use storage::SavedDesignSweep;

use super::network_import::{circuit_engine, quantity::unit_names};
use super::result_conditions::display_number;
use super::study::initial_solver_settings;
use super::*;

pub(crate) const DESIGN_SWEEP_PROFILE: &str = "rfad.design-sweep/0.1";
const MAX_RESPONSE: usize = 256 * 1024;
const MAX_STUDIES: usize = 32;
const INITIAL_SETTING_SOURCE: &str = "명시 수치 설정의 초기 제안; 수렴 미검증";

struct NumericalField
{
    id: &'static str,
    label: &'static str,
    dimension: &'static str,
    unit: &'static str,
    scale: f64,
    integer: bool,
}

impl NumericalField
{
    const fn new(id: &'static str, label: &'static str, dimension: &'static str, unit: &'static str, scale: f64, integer: bool) -> Self
    {
        Self {id,label,dimension,unit,scale,integer}
    }

    /// @brief 설정의 기존 수치와 표시용 SI 수량을 별도로 반환한다.
    fn describe(&self, value: Option<f64>) -> Value
    {
        let mut field = json!({"id":self.id,"label":self.label,"dimension":self.dimension,"unit":self.unit,
            "integer":self.integer,"units":unit_names(self.dimension),"quantity":null,"text":"","current":value,
            "eligible":value.is_some(),"reason":"기준 설정에 없는 선택 항목입니다."});
        if let Some(value) = value
        {
            let (unit,scale) = if self.dimension == "frequency" { frequency_unit(value) } else { (self.unit,self.scale) };
            let si = value * self.scale;
            field["quantity"] = json!({"value_si":si,"dimension":self.dimension,"display_unit":unit,
                "status":"user_entered","source_refs":[INITIAL_SETTING_SOURCE]});
            field["text"] = json!(display_number(si / scale));
            field["display_unit"] = json!(unit);
            field["reason"] = Value::Null;
        }
        field
    }
}

const NUMERICAL_FIELDS: &[NumericalField] = &[
    NumericalField::new("frequency_hz.start","시작 주파수","frequency","Hz",1.,false),
    NumericalField::new("frequency_hz.stop","끝 주파수","frequency","Hz",1.,false),
    NumericalField::new("frequency_hz.count","주파수 표본 수","dimensionless","1",1.,true),
    NumericalField::new("grid_mm","전역 격자 간격","length","mm",1e-3,false),
    NumericalField::new("air_padding_mm","공기 여백","length","mm",1e-3,false),
    NumericalField::new("curve_tolerance_mm","곡선 근사 오차","length","mm",1e-3,false),
    NumericalField::new("max_timesteps","시간 단계 상한","dimensionless","1",1.,true),
    NumericalField::new("end_criterion","에너지 종료 기준","dimensionless","1",1.,false),
    NumericalField::new("feature_subdivisions","임계 구간 분할 수","dimensionless","1",1.,true),
    NumericalField::new("radiation.box_clearance_mm","방사 기록 상자 거리","length","mm",1e-3,false),
    NumericalField::new("radiation.theta_step_deg","방사 theta 간격","angle","deg",std::f64::consts::PI / 180.,true),
    NumericalField::new("radiation.phi_step_deg","방사 phi 간격","angle","deg",std::f64::consts::PI / 180.,true),
];

/// @brief 읽기 검토, 봉인과 재현이 같은 개정과 정규 정의를 사용한다.
struct PreparedSweep
{
    review: Value,
    document: Value,
    specification: Value,
    network: Value,
    engine: Value,
    runtime: Value,
    grid_inputs: Option<Vec<Value>>,
}

impl Project
{
    /// @brief 현재 개정과 구성된 런타임을 고정해 읽기 전용 후보 검토를 수행한다.
    pub(crate) fn preview_design_sweep(&self, input: &Value, executable: Option<&Path>) -> Result<Value>
    {
        Ok(self.prepare_design_sweep(input,executable)?.review)
    }

    fn prepare_design_sweep(&self, input: &Value, executable: Option<&Path>) -> Result<PreparedSweep>
    {
        self.prepare_sweep_from_revision(self.sweep_source(input)?,&input["specification"],executable)
    }

    fn sweep_source(&self, input: &Value) -> Result<Value>
    {
        let revision = preview_input::identity(&input["expected_revision"])?;
        if revision != self.head()
        {
            return Err(Error::Conflict("연구 입력의 기준 개정이 바뀌었습니다. 다시 조회하십시오."));
        }
        self.read_revision(revision)
    }

    fn prepare_sweep_from_revision(&self, document: Value, raw: &Value, executable: Option<&Path>) -> Result<PreparedSweep>
    {
        preview_input::validate_contract(raw)?;
        match raw["type"].as_str()
        {
            Some("circuit_sweep") => self.prepare_circuit_sweep(document,raw),
            Some("numerical_study") => self.prepare_numerical_sweep(document,raw,executable),
            Some("grid_sweep") => self.prepare_grid_sweep(document,raw,executable),
            _ => Err(Error::Unsupported("지원하지 않는 연구 종류입니다.")),
        }
    }

    /// @brief 현재 기준의 설계·회로 자료와 파일을 고정해 창이나 공개 서비스에 전달한다.
    pub(crate) fn design_sweep_context(&self, runtime_configured: bool) -> Result<Value>
    {
        let document = self.read_revision(self.head())?;
        let settings = initial_solver_settings();
        let start = settings["frequency_hz"]["start"].as_f64().expect("시작 주파수 초기값");
        let stop = settings["frequency_hz"]["stop"].as_f64().expect("끝 주파수 초기값");
        let frequencies = [start, (start + stop) / 2., stop];
        let optional = json!({"radiation":{"frequency_hz":frequencies,"theta_step_deg":15,
            "phi_step_deg":15,"box_clearance_mm":30},"feature_subdivisions":1,
            "power_balance":{"max_relative_residual":0.03}});
        let fields = NUMERICAL_FIELDS.iter().map(|field| field.describe(setting(&settings,field.id))).collect::<Vec<_>>();
        let optional_fields = NUMERICAL_FIELDS.iter().filter_map(|field| {
            setting(&optional,field.id).map(|value| field.describe(Some(value)))
        }).collect::<Vec<_>>();
        let radiation = frequencies.map(|value| json!({"quantity":{"value_si":value,"dimension":"frequency","display_unit":"GHz",
            "status":"user_entered","source_refs":["명시 방사 표본의 초기 제안; 수렴 미검증"]},
            "text":display_number(value / 1e9),"unit":"GHz"}));
        let (circuits,datasets) = self.design_sweep_network_inputs(&document)?;
        let parameters = sweep_parameters(&document)?;
        let targets = project_rows(&document["targets"], &["id","name","revision_id","port_id","reference_impedance","criteria"])?;
        let ports = project_rows(&document["ports"], &["id","name","reference_plane"])?;
        let initial = json!({"schema":"rfad.design-sweep-spec/0.1","name":"새 설계 변수 스윕","type":"grid_sweep",
            "combination":"cartesian","variables":[],"rows":[],"settings":settings,"network":null,"target_ids":[],"target_contexts":[],
            "budget":{"max_candidates":128,"max_native_solves":128,"wall_seconds":3600,"ram_bytes":2_u64 << 30,
                "disk_bytes":4_u64 << 30,"concurrency":1},"source_refs":[]});
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"project_id":self.id(),"revision_id":self.head(),
            "capabilities":{"types":["grid_sweep","numerical_study","circuit_sweep"],"combinations":["cartesian","paired","explicit_rows"],
                "runtime_configured":runtime_configured,"network_engine":circuit_engine(),
                "native_checkpoint_resume":false,"physical_validation":"not_established"},
            "parameters":parameters,"numerical_fields":fields,"optional_settings_defaults":optional,
            "optional_numerical_fields":optional_fields,"optional_radiation_frequencies":radiation,
            "circuits":circuits,"datasets":datasets,"targets":targets,"ports":ports,"initial_specification":initial,
            "budget_display":{"wall_seconds":{"text":"60","unit":"min"},"ram_bytes":{"text":"2","unit":"GiB"},
                "disk_bytes":{"text":"4","unit":"GiB"}},
            "budget_limits":{"max_candidates":128,"max_native_solves":128,"concurrency":1,"max_studies":MAX_STUDIES},
            "material_defaults_supplied":false}))
    }
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_RESPONSE
    {
        return Err(Error::Resource("연구 조회 응답이 256 KiB를 초과했습니다. 더 작은 페이지를 요청하십시오."));
    }
    Ok(value)
}

fn project_rows(list: &Value, keys: &[&str]) -> Result<Vec<Value>>
{
    let rows = list.as_array().ok_or(Error::Integrity("연구 기준의 목록 형식이 다릅니다."))?;
    Ok(rows.iter().map(|row| {
        let fields = keys.iter().map(|key| ((*key).to_owned(),row[*key].clone()));
        Value::Object(fields.collect())
    }).collect())
}

fn sweep_parameters(document: &Value) -> Result<Vec<Value>>
{
    let parameters = document["parameters"].as_object().ok_or(Error::Integrity("연구 기준의 매개변수 형식이 다릅니다."))?;
    let ordered = parameters.iter().collect::<BTreeMap<_,_>>();
    ordered.into_iter().map(|(id,parameter)| {
        let quantity = &parameter["quantity"];
        let dimension = quantity["dimension"].as_str().ok_or(Error::Integrity("설계 변수의 물리 차원이 없습니다."))?;
        let read_only = parameter.get("expression").is_some();
        let reason = if read_only { "표현식 매개변수는 종속 입력을 변경하십시오." } else { "" };
        Ok(json!({"kind":"parameter","id":id,"name":parameter["name"],"dimension":dimension,"quantity":quantity,
            "read_only":read_only,"eligible":!read_only,"reason":reason,"units":unit_names(dimension)}))
    }).collect()
}

fn setting(settings: &Value, id: &str) -> Option<f64>
{
    id.split('.').try_fold(settings, |value,key| value.get(key)).and_then(Value::as_f64)
}

/// @brief 외부 회로 스윕도 네이티브 결합에서 사용한 고정 부하 조건 판독 원문을 식별한다.
#[cfg(test)]
#[test]
fn sweep_engine_pins_matching_input_source()
{
    let engine = circuit_preview::sweep_engine();
    assert_eq!(engine["sources"]["coupling/input.rs"],
        sha256(include_bytes!("network_import/circuit/coupling/input.rs")));
}

fn frequency_unit(value: f64) -> (&'static str, f64)
{
    [("GHz",1e9),("MHz",1e6),("kHz",1e3)].into_iter()
        .find(|(_,scale)| value.abs() >= *scale).unwrap_or(("Hz",1.))
}
