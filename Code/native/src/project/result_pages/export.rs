//! @brief 출처와 고정 핀을 검증한 결과만 공개 계약의 전송 파일로 만든다.

use super::{Project, ResultSource, revision_info};
use crate::project::network_page::{NETWORK_EXPORT_LIMIT, NetworkPage};
use crate::canonical::{canonical_bytes, sha256};
use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const ENVELOPE_LIMIT: usize = 900 * 1024;

/// @brief 고정 원문과 조건을 별도 파일로 게시할 수 있도록 준비한 자료다.
pub struct PreparedResultExport
{
    file_name: String,
    bytes: Vec<u8>,
    sidecar: Value,
    workspace: PathBuf,
}

impl PreparedResultExport
{
    /// @brief 저장 대화상자에서 제공할 유효한 기본 파일 이름이다.
    pub fn file_name(&self) -> &str
    {
        if super::export_files::valid_name(&self.file_name)
        {
            &self.file_name
        }
        else
        {
            "network.bin"
        }
    }

    /// @brief 외부 경로에 교환 파일과 조건 파일을 함께 게시한다.
    pub fn save_to(self, path: &Path) -> Result<PathBuf>
    {
        super::export_files::publish_pair(path, &self.workspace, &self.bytes, &self.sidecar)
    }

    fn envelope(self, source: &Value, pin: &Value) -> Result<Value>
    {
        let response = json!({"profile":"rfad.network-workspace/0.1","source":source,"pin":pin,"file_name":self.file_name,
            "content_base64":STANDARD.encode(&self.bytes),"sha256":sha256(&self.bytes),"bytes":self.bytes.len(),"sidecar":self.sidecar});
        if canonical_bytes(&response)?.len() > ENVELOPE_LIMIT
        {
            return Err(Error::Resource("결과와 과거 조건의 내보내기 응답이 900 KiB를 초과했습니다."));
        }
        Ok(response)
    }
}

impl Project
{
    /// @brief 불변 자료와 당시 조건을 내보내며 개정과 산출물을 새로 게시하지 않는다.
    pub fn export_pinned_result(&self, source: &Value, pin: &Value, format: &str) -> Result<Value>
    {
        self.prepare_result_export(source, pin, format)?.envelope(source, pin)
    }

    /// @brief 선택한 핀의 원문과 조건을 같은 프로젝트 코어에서 읽는다.
    pub fn prepare_result_export(&self, source: &Value, pin: &Value, format: &str) -> Result<PreparedResultExport>
    {
        let result = self.pinned_source(source, pin)?;
        let table = NetworkPage::decode(&result.dataset)?;
        let entry = &result.record["entry"];
        let mut mapping = Value::Null;
        let (bytes, file_name) = match format
        {
            "csv" =>
            {
                let (bytes, csv_mapping) = table.export_csv()?;
                mapping = csv_mapping;
                (bytes, "network.csv".to_owned())
            }
            "touchstone" => (table.export_touchstone()?, format!("network.{}", table.export_touchstone_suffix())),
            "hdf5" =>
            {
                let bytes = if entry["normalized_hdf5"].is_null()
                {
                    table.export_hdf5(&result.dataset)?
                }
                else
                {
                    self.read_network_export_reference(&entry["normalized_hdf5"])?
                };
                (bytes, "network.h5".to_owned())
            }
            "source" if !entry["raw"].is_null() =>
            {
                let bytes = self.read_network_export_reference(&entry["raw"])?;
                let name = result.dataset["provenance"]["source_file_name"].as_str().filter(|name| {
                    (1..=128).contains(&name.chars().count()) && !name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
                        && !name.ends_with(['.', ' '])
                }).unwrap_or("network.bin");
                (bytes, name.to_owned())
            }
            "source" if source["kind"] == "solver" =>
            {
                if !fits_file(&result.artifact)
                {
                    return Err(Error::Resource("이 전송 profile의 내보내기 상한 512 KiB를 초과했습니다."));
                }
                let run = serde_json::from_value(source["artifact_id"].clone())?;
                (self.read_solver_output(run, &result.artifact)?, "network.json".to_owned())
            }
            "source" => return Err(Error::Conflict("파생 결과에는 가져온 원문 파일이 없습니다. 정규 CSV 또는 HDF5를 선택하세요.")),
            _ => return Err(Error::Unsupported("지원하지 않는 결과 내보내기 형식입니다.")),
        };
        let sidecar = json!({"schema":"rfad.network-export/0.1","export_context_schema":"rfad.result-export-context/0.1",
            "source":source,"pin":pin,"dataset":entry,"dataset_artifact":result.artifact,
            "descriptor":table.descriptor(&result.dataset),"provenance":result.dataset["provenance"],"mapping":mapping,
            "source_revision":revision_info(&result.document)?,"source_snapshot":result.snapshot,
            "source_document_role":result.document_role,"selection_values":[],"historical_assessments":result.assessments,
            "physical_validation":"not_established","numerical_details":numerical_details(&result),"source_unmodified":true});
        let workspace = self.root.parent().filter(|parent| parent.file_name().and_then(|part| part.to_str())
            .is_some_and(|part| part.eq_ignore_ascii_case("projects"))).and_then(Path::parent).unwrap_or(&self.root).to_owned();
        Ok(PreparedResultExport {file_name, bytes, sidecar, workspace})
    }

    fn read_network_export_reference(&self, reference: &Value) -> Result<Vec<u8>>
    {
        let prefix = format!("{}/", self.api_path()?);
        if !reference["uri"].as_str().is_some_and(|uri| uri.starts_with(&prefix))
        {
            return Err(Error::Integrity("결과 파일이 현재 프로젝트 저장 영역에 속하지 않습니다."));
        }
        self.read_artifact_reference(reference, NETWORK_EXPORT_LIMIT as u64).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
                Error::MissingArtifact("봉인한 결과 내보내기 파일이 없습니다."),
            error => error,
        })
    }
}

pub(super) fn available_formats(result: &ResultSource, table: &NetworkPage) -> Vec<&'static str>
{
    let mut formats = vec!["csv"];
    if table.export_touchstone().is_ok()
    {
        formats.push("touchstone");
    }
    formats.push("hdf5");
    if fits_file(&result.record["entry"]["raw"]) || (result.document_role == "calculation_snapshot" && fits_file(&result.artifact))
    {
        formats.push("source");
    }
    formats
}

fn fits_file(reference: &Value) -> bool
{
    reference["bytes"].as_u64().is_some_and(|length| (1..=NETWORK_EXPORT_LIMIT as u64).contains(&length))
}

fn numerical_details(result: &ResultSource) -> Value
{
    let recorded = result.document_role == "calculation_snapshot";
    let reason = if recorded
    {
        "봉인된 표본입니다. 물리 정확도와 격자 독립 수렴은 별도 검증이 필요합니다."
    }
    else
    {
        "이 원본에 연결된 전자기 해석 종료 기록이 없습니다. 회로 계산이나 가져온 값을 수렴 검증으로 바꾸지 않습니다."
    };
    json!({"formal_convergence":"not_established","solver_assessment":null,"termination":null,
        "candidate_state":null,"candidate_outcome":null,"status":if recorded {"not_recorded"} else {"not_assessed"},"reason":reason})
}
