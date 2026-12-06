//! @brief 현재 저장 개정과 공개 설정에서 네이티브 준비와 같은 격자를 읽는다.

use super::{Project, design_sweep::validate_condition, design_validation::{DesignPurpose, declared_em_diagnostics, job_error, preflight},
    study::native_pcb_settings};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) const METHOD: &str = "solver.preview";
pub(crate) const PROFILE: &str = "rfad.solver-preview/0.1";

pub struct PreparedSolverPreview
{
    document: Value,
    snapshot: Value,
    settings: Value,
    executable: PathBuf,
}

impl PreparedSolverPreview
{
    /// @brief 작업을 게시하지 않고 화면과 독립적으로 네이티브 격자와 진단을 계산한다.
    pub fn compute(self) -> Value
    {
        match super::solver_jobs::public_pcb_plan(self.snapshot, self.document.clone(), self.settings, &self.executable)
            .and_then(|plan| desktop_review(&plan))
        {
            Ok(report) => report,
            Err(error) => blocking(&self.document, &error),
        }
    }
}

impl Project
{
    /// @brief 같은 저장 개정의 설계와 이름 있는 조건을 고정하여 화면 작업에 넘긴다.
    pub fn desktop_prepare_solver_preview(&self, expected: Uuid, condition: Uuid) -> Result<PreparedSolverPreview>
    {
        if expected != self.saved_revision()
        {
            return Err(Error::Conflict("미리 볼 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let settings = super::solver_conditions::records(&document).iter().find(|row| row["id"] == json!(condition))
            .ok_or(Error::MissingArtifact("선택한 저장 해석 조건이 없습니다."))?["settings"].clone();
        let executable = crate::native_openems().ok_or(Error::Unsupported("openEMS 실행 환경의 연결을 확인하세요."))?;
        let snapshot = self.snapshot_reference(expected, &document, Uuid::nil(), "", 0)?;
        Ok(PreparedSolverPreview { document, snapshot, settings, executable })
    }

    /// @brief 원본 개정을 검토하고 프로젝트 파일이나 실행 작업을 만들지 않는다.
    pub(crate) fn preview_solver(&self, input: &Value, executable: Option<&Path>) -> Result<Value>
    {
        if !input.as_object().is_some_and(|fields| fields.contains_key("expected_revision") && fields.contains_key("settings")
            && fields.keys().all(|key| matches!(key.as_str(),"expected_revision" | "settings" | "include_all_diagnostics")))
        {
            return Err(Error::Schema("해석 미리보기에 기준 개정과 설정이 필요합니다."));
        }
        let all = input.get("include_all_diagnostics").map_or(Some(false), Value::as_bool)
            .ok_or(Error::Schema("일괄 진단 사용 여부는 참 또는 거짓으로 입력하세요."))?;
        let expected = crate::physical_setup::identity(&input["expected_revision"])?;
        if expected != self.head()
        {
            return Err(Error::Conflict("해석 입력이 바뀌었습니다. 조건을 다시 확인하세요."));
        }
        let document = self.read_revision(expected)?;
        let executable = executable.ok_or(Error::Unsupported("openEMS 실행 환경의 연결을 확인하세요."))?;
        let public = &input["settings"];
        let review = preview_document(&document, public, executable, false, || self.snapshot_reference(expected, &document, Uuid::nil(), "", 0));
        match review
        {
            Ok(result) => Ok(result),
            Err(error) if all => Ok(blocking(&document,&error)),
            Err(error) => Err(error),
        }
    }
}

/// @brief 계산에 쓰인 재료 및 실행 환경 정보를 데스크톱 검토에 덧붙인다.
fn desktop_review(plan: &Value) -> Result<Value>
{
    let mut report = crate::solver::preview_pcb(plan, true)?;
    let projection = &plan["case"]["projection"];
    let mut used = BTreeSet::new();
    for source in projection["property_sources"].as_array().into_iter().flatten()
    {
        if let Some(id) = source["conducting_sheet"]["material_id"].as_str().or(source["material_id"].as_str())
        {
            used.insert(id);
        }
    }
    let materials = plan["source_semantics"]["materials"].as_array().into_iter().flatten()
        .filter(|row| row["id"].as_str().is_some_and(|id| used.contains(id)))
        .map(|row| json!({"id":row["id"],"name":row["name"],"source_refs":row["source_refs"],
            "epsilon_r":row["epsilon_r"],"tan_delta":row["tan_delta"],"conductivity":row["conductivity"]}))
        .collect::<Vec<_>>();
    report["desktop_scope"] = json!({"runtime":plan["runtime_identity"],"model_report":plan["model_report"],
        "materials":materials});
    report["execution_estimate"]["excitation_wall_limit_seconds"] = json!(crate::solver::PCB_EXCITATION_LIMIT_SECONDS);
    Ok(report)
}

fn preview_document(document: &Value, public: &Value, executable: &Path, include_radiation_recording: bool,
    snapshot: impl FnOnce() -> Result<Value>) -> Result<Value>
{
    let settings = native_settings(document, public)?;
    let plan = crate::solver::make_public_pcb_plan(snapshot()?, document.clone(), settings, public, executable)?;
    crate::solver::preview_pcb(&plan, include_radiation_recording)
}

/// @brief 계획과 미리보기에서 같은 공개 설정을 네이티브 입력으로 옮긴다.
pub(super) fn native_settings(document: &Value, public: &Value) -> Result<Value>
{
    validate_condition(public)?;
    let ports = document["ports"].as_array().map_or(0, Vec::len);
    if ports > 1
    {
        for (key,path) in [("field_probe","settings.field_probe"),("power_balance","settings.power_balance"),("radiation","settings.radiation")]
        {
            if public.get(key).is_some()
            {
                return Err(Error::Unsupported("다중 급전 S 행렬에서는 추가 전계, 방사 또는 손실 기록을 해제하세요.").at_field(path));
            }
        }
    }
    let unavailable = [("power_balance","settings.power_balance"),("compute_profile","settings.compute_profile"),
        ("via_junctions","settings.via_junctions"),
        ("material_bands","settings.material_bands"),("symmetry_plane","settings.symmetry_plane")];
    if let Some((_,path)) = unavailable.into_iter().find(|(key,_)| public.get(*key).is_some())
    {
        return Err(Error::Unsupported("선택한 옵션의 네이티브 PCB 격자 계산을 지원하지 않습니다.").at_field(path));
    }
    if public["local_mesh"].as_array().into_iter().flatten().any(|rule| !matches!(rule["kind"].as_str(),Some("gap" | "port")))
    {
        return Err(Error::Unsupported("현재 네이티브 국부 격자는 명시 간극과 저장 급전을 지원합니다.").at_field("settings.local_mesh"));
    }
    if let Some(violation) = declared_em_diagnostics(document)?.first()
    {
        return Err(Error::Diagnostic {code:"E_DESIGN_CONSTRAINT",
            message:"선언한 설계 제약/연결/제조 규칙 위반을 해결하십시오.", details:violation["details"].clone()});
    }
    let name = document["metadata"]["name"].as_str().ok_or(Error::Schema("해석할 프로젝트의 이름이 필요합니다."))?;
    native_pcb_settings(public,name)
}

fn blocking(document: &Value, error: &Error) -> Value
{
    let mut first = job_error(error);
    match error
    {
        Error::FieldContext {path,..} => first["details"] = json!({"field_path":path}),
        Error::Diagnostic {details,..} => first["details"] = details.clone(),
        _ => (),
    }
    let mut keys = BTreeSet::new();
    let mut rows = Vec::new();
    for row in std::iter::once(first).chain(preflight(document,DesignPurpose::Em).unwrap_or_default())
    {
        let key = row["details"]["field_path"].as_str().or(row["code"].as_str()).unwrap_or_default().to_owned();
        if row["severity"] == "blocking" && keys.insert(key)
        {
            rows.push(row);
        }
    }
    let count = rows.len();
    rows.truncate(128);
    json!({"revision_id":document["revision_id"],"blocking_diagnostics":rows,"blocking_total":count})
}
