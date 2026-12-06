//! @brief 출처와 고정 핀을 검증한 결과만 공개 계약의 전송 파일로 만든다.

use super::{Project, ResultSource, revision_info};
use crate::project::network_page::{NETWORK_EXPORT_LIMIT, NetworkPage};
use crate::canonical::{canonical_bytes, sha256};
use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use uuid::Uuid;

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
        export_response(&self.file_name,&self.bytes,self.sidecar,Some((source,pin)))
    }
}

impl Project
{
    /// @brief 현재 개정의 원래 복소 자료를 공개 교환 응답으로 읽는다.
    pub(crate) fn read_network_export(&self, expected: Uuid, dataset_id: Uuid, format: &str) -> Result<Value>
    {
        let (dataset,entry) = self.current_network_record(expected,dataset_id)?;
        let table = NetworkPage::decode(&dataset)?;
        let source_name = if entry["kind"] == "solver" {"network.json"} else {"network.bin"};
        let (bytes,file_name,mapping) = self.encode_network_files(&dataset,&table,&entry,format,source_name)?;
        let sidecar = json!({"schema":"rfad.network-export/0.1","dataset":entry,
            "descriptor":table.descriptor(&dataset),"provenance":dataset["provenance"],"mapping":mapping,
            "physical_validation":"not_established","source_unmodified":true});
        export_response(&file_name,&bytes,sidecar,None)
    }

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
        let (bytes,file_name,mapping) = if format == "source" && matches!(source["kind"].as_str(),Some("solver" | "sweep")) && entry["raw"].is_null()
        {
            if !fits_file(&result.artifact)
            {
                return Err(Error::Resource("이 전송 profile의 내보내기 상한 512 KiB를 초과했습니다."));
            }
            let bytes = if source["kind"] == "solver"
            {
                let run = serde_json::from_value(source["artifact_id"].clone())?;
                self.read_solver_output(run,&result.artifact)?
            }
            else
            {
                self.read_artifact_reference(&result.artifact,NETWORK_EXPORT_LIMIT as u64)?
            };
            (bytes,"network.json".to_owned(),Value::Null)
        }
        else
        {
            self.encode_network_files(&result.dataset,&table,entry,format,"network.bin")?
        };
        let sidecar = pinned_export_context(source, pin, &result, &table, mapping)?;
        let workspace = self.protected_workspace().to_owned();
        Ok(PreparedResultExport {file_name, bytes, sidecar, workspace})
    }

    /// @brief 같은 원본의 고정 마커, 시도와 기준면을 데스크톱 CSV 게시용으로 준비한다.
    pub fn prepare_marker_export(
        &self, source: &Value, pin: &Value, channel: [usize; 2], frequencies_hz: Vec<f64>,
    ) -> Result<PreparedResultExport>
    {
        let result = self.pinned_source(source, pin)?;
        let table = NetworkPage::decode(&result.dataset)?;
        let (bytes, count) = table.export_marker_csv(channel, frequencies_hz)?;
        let mut sidecar = pinned_export_context(source, pin, &result, &table, Value::Null)?;
        sidecar["schema"] = json!("rfad.network-marker-export/0.1");
        let [row, column] = channel;
        sidecar["marker_selection"] = json!({"channel":{"row":row,"column":column},
            "count":count,"frequency_unit":"Hz","data_sha256":sha256(&bytes)});
        let workspace = self.protected_workspace().to_owned();
        Ok(PreparedResultExport {file_name:"network-markers.csv".to_owned(), bytes, sidecar, workspace})
    }

    /// @brief 고정 NF2FF 결과에서 선택한 주파수와 θ의 전체 직접 φ 표본을 내보낸다.
    pub fn prepare_radiation_export(
        &self, source: &Value, pin: &Value, frequency: usize, theta: usize,
    ) -> Result<PreparedResultExport>
    {
        let request = json!({"frequency_index":frequency,"theta_offset":theta,"theta_limit":1});
        let page = self.read_pinned_radiation(source, pin, &request)?;
        let (bytes, count) = radiation_csv(&page, frequency)?;
        let sidecar = json!({
            "schema":"rfad.radiation-polarization-export/0.1","source":source,"pin":pin,
            "snapshot":page["snapshot"],"source_refs":page["source_refs"],"reference_scope":page["reference_scope"],
            "frequency_index":frequency,"frequency_hz":page["frequency_hz"][frequency],
            "theta_index":theta,"theta_deg":page["theta_deg"][0],"phi_count":count,
            "angle_unit":"degree","electric_field_unit":page["electric_field_unit"],
            "axial_ratio_unit":"dB","polarization_convention":page["polarization_convention"],
            "center_m":page["center_m"],"radius_m":page["radius_m"],
            "interpolation":page["interpolation"],"status":page["status"],"physics_validated":page["physics_validated"],
            "data_sha256":sha256(&bytes)
        });
        let workspace = self.protected_workspace().to_owned();
        Ok(PreparedResultExport {file_name:"편파-수치.csv".to_owned(), bytes, sidecar, workspace})
    }

    /// @brief 현재 라이브러리와 고정 결과에 같은 교환 형식 및 파일 상한을 적용한다.
    fn encode_network_files(&self, dataset: &Value, table: &NetworkPage, entry: &Value, format: &str, source_name: &str)
        -> Result<(Vec<u8>,String,Value)>
    {
        let response = match format
        {
            "csv" =>
            {
                let (bytes,mapping) = table.export_csv()?;
                (bytes,"network.csv".to_owned(),mapping)
            }
            "touchstone" => (table.export_touchstone()?,format!("network.{}",table.export_touchstone_suffix()),Value::Null),
            "hdf5" =>
            {
                let bytes = if entry["normalized_hdf5"].is_null()
                {
                    table.export_hdf5(dataset)?
                }
                else
                {
                    self.read_network_export_reference(&entry["normalized_hdf5"])?
                };
                (bytes,"network.h5".to_owned(),Value::Null)
            }
            "source" if !entry["raw"].is_null() =>
            {
                let bytes = self.read_network_export_reference(&entry["raw"])?;
                let name = dataset["provenance"]["source_file_name"].as_str().filter(|name| {
                    (1..=128).contains(&name.chars().count()) && !name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
                        && !name.ends_with(['.', ' '])
                }).unwrap_or(source_name);
                (bytes,name.to_owned(),Value::Null)
            }
            "source" => return Err(Error::Conflict("파생 결과에는 가져온 원문 파일이 없습니다. 정규 CSV 또는 HDF5를 선택하세요.")),
            _ => return Err(Error::Unsupported("지원하지 않는 결과 내보내기 형식입니다.")),
        };
        Ok(response)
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

/// @brief 기록한 수치 정밀도를 유지하고 정의되지 않은 물리량은 상태와 빈 셀로 구분한다.
fn radiation_csv(page: &Value, frequency: usize) -> Result<(Vec<u8>,usize)>
{
    let phi = page["phi_deg"].as_array().filter(|samples| !samples.is_empty())
        .ok_or(Error::Resource("내보낼 직접 φ 표본이 없습니다."))?;
    let mut csv = concat!(
        "frequency_hz,theta_deg,phi_deg,e_theta_re,e_theta_im,e_phi_re,e_phi_im,",
        "rhcp_re,rhcp_im,lhcp_re,lhcp_im,axial_ratio_db,axial_ratio_state,relative_phase_deg,relative_phase_state\n"
    ).to_owned();
    for (index, azimuth) in phi.iter().enumerate()
    {
        let e_theta = &page["e_theta"][0][index];
        let e_phi = &page["e_phi"][0][index];
        let polar = &page["polarization"][0][index];
        let right = &polar["rhcp_ri"];
        let left = &polar["lhcp_ri"];
        let cells = [
            &page["frequency_hz"][frequency], &page["theta_deg"][0], azimuth,
            &e_theta[0], &e_theta[1], &e_phi[0], &e_phi[1], &right[0], &right[1], &left[0], &left[1],
            &polar["axial_ratio_db"], &polar["axial_ratio_state"], &polar["relative_phase_deg"], &polar["relative_phase_state"],
        ];
        csv.push_str(&cells.map(|value| match value
        {
            Value::Null => String::new(),
            Value::String(state) => state.to_owned(),
            _ => value.to_string(),
        }).join(","));
        csv.push('\n');
    }
    Ok((csv.into_bytes(), phi.len()))
}

#[cfg(test)]
mod radiation_export_tests
{
    use super::*;

    /// @brief 선편파의 무한 축비와 정의되지 않은 위상을 실제 0과 구분한다.
    #[test]
    fn radiation_csv_keeps_all_angles_and_undefined_states()
    {
        let page = json!({"frequency_hz":[2.8e9,3.4e9],"theta_deg":[30],"phi_deg":[0,30],
            "e_theta":[[[1,0],[1,0]]],"e_phi":[[[0,0],[0,1]]],
            "polarization":[[{"rhcp_ri":[1,0],"lhcp_ri":[1,0],"axial_ratio_db":null,
                "axial_ratio_state":"infinite_linear","relative_phase_deg":null,"relative_phase_state":"undefined_zero_component"},
                {"rhcp_ri":[0,0],"lhcp_ri":[1,0],"axial_ratio_db":0,"axial_ratio_state":"circular",
                "relative_phase_deg":90,"relative_phase_state":"defined"}]]});
        let (bytes,count) = radiation_csv(&page,1).unwrap();
        let csv = std::str::from_utf8(&bytes).unwrap();
        let rows = csv.lines().skip(1).collect::<Vec<_>>();
        assert_eq!(count,2);
        assert_eq!(rows,[
            "3400000000.0,30,0,1,0,0,0,1,0,1,0,,infinite_linear,,undefined_zero_component",
            "3400000000.0,30,30,1,0,0,1,0,0,1,0,0,circular,90,defined",
        ]);
    }
}

fn pinned_export_context(source: &Value, pin: &Value, result: &ResultSource, table: &NetworkPage, mapping: Value) -> Result<Value>
{
    Ok(json!({"schema":"rfad.network-export/0.1","export_context_schema":"rfad.result-export-context/0.1",
        "source":source,"pin":pin,"dataset":result.record["entry"],"dataset_artifact":result.artifact,
        "descriptor":table.descriptor(&result.dataset),"provenance":result.dataset["provenance"],"mapping":mapping,
        "source_revision":revision_info(&result.document)?,"source_snapshot":result.snapshot,
        "source_document_role":result.document_role,"selection_values":result.selection_values(),"historical_assessments":result.assessments,
        "physical_validation":"not_established","numerical_details":numerical_details(result),"source_unmodified":true}))
}

fn export_response(file_name: &str, bytes: &[u8], sidecar: Value, identity: Option<(&Value,&Value)>) -> Result<Value>
{
    let mut response = json!({"profile":"rfad.network-workspace/0.1","file_name":file_name,
        "content_base64":STANDARD.encode(bytes),"sha256":sha256(bytes),"bytes":bytes.len(),"sidecar":sidecar});
    if let Some((source,pin)) = identity
    {
        response["source"] = source.clone();
        response["pin"] = pin.clone();
    }
    if canonical_bytes(&response)?.len() > ENVELOPE_LIMIT
    {
        return Err(Error::Resource("결과와 과거 조건의 내보내기 응답이 900 KiB를 초과했습니다."));
    }
    Ok(response)
}

pub(super) fn available_formats(result: &ResultSource, table: &NetworkPage) -> Vec<&'static str>
{
    let mut formats = vec!["csv"];
    if table.export_touchstone().is_ok()
    {
        formats.push("touchstone");
    }
    formats.push("hdf5");
    if fits_file(&result.record["entry"]["raw"]) || ((result.document_role == "calculation_snapshot" || result.sweep.is_some()) && fits_file(&result.artifact))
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
