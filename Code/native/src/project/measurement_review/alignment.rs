//! @brief 정렬에서 계산한 복소 자료, 진단과 원래 표본 계보를 함께 봉인한다.

mod operations;
mod renormalize;

use super::*;

const ALIGNMENT_LIMIT: usize = 256 * 1024;
const ARTIFACT_LIMIT: usize = 8 * 1024 * 1024;

impl Project
{
    /// @brief 정렬 산출물 및 이력을 원본과 독립된 자료로 검토한다.
    pub(super) fn prepare_alignment(&self, document: &Value, input: &Value, id: Uuid, revision: Uuid) -> Result<MeasurementOutput>
    {
        let parameters = &input["parameters"];
        result_source_input(&parameters["source"])?;
        result_pin_input(&parameters["pin"])?;
        let selected = self.select_measurement_comparison(parameters)?;
        let original = &selected.source.dataset;
        NetworkPage::decode(original)?;
        let specification = operations::normalize(&parameters["specification"], original)?;
        let path = self.api_path()?;
        let (engine, manifest_uri, manifest) = measurement_engine(&path)?;
        let identity = json!({"schema":"tracewave.native-measurement-alignment/0.1","version":env!("CARGO_PKG_VERSION"),
            "host_identity_hash":engine["host_identity_hash"],"operations":["permute_ports","renormalize","linear_ri"]});
        let worker_input = json!({"operation":"measurement.align","inputs":{"dataset":original,"specification":specification}});
        let input_hash = sha256(&canonical_bytes(&worker_input)?);
        let mut calculated = operations::run(original, &specification, &identity)?;
        let execution = json!({"schema":"rfad.host-execution/0.1","operation":"measurement.align","input_sha256":input_hash,
            "identity_hash":canonical_hash(&identity)?,"result_hash":canonical_hash(&calculated)?});
        let mut dataset = calculated["dataset"].take();
        if dataset["provenance"].get("measurement_alignment_records").is_none()
        {
            dataset["provenance"]["measurement_alignment_records"] = json!([]);
        }
        dataset["provenance"]["measurement_alignment_records"].as_array_mut().filter(|items| items.len() < 32)
            .ok_or(Error::Resource("측정 정렬 출처의 형식 또는 32개 이력 상한을 확인하십시오."))?
            .push(json!({"source":parameters["source"],"pin":parameters["pin"],"record":parameters["record"],
                "host_source":engine["host_source"],"execution":execution,"original_input":parameters["specification"],
                "uncertainty_propagation":"not_performed"}));
        super::super::network_import::validate_source_json(&dataset["provenance"])?;
        if canonical_bytes(&dataset["provenance"])?.len() > 64 * 1024
        {
            return Err(Error::Resource("측정 정렬의 원래 출처가 64 KiB를 초과했습니다."));
        }
        let dataset_raw = canonical_bytes(&dataset)?;
        let ports = dataset["port_ids"].as_array().map_or(0, Vec::len);
        let dataset_limit = if ports <= 4 {1024 * 1024} else {4 * 1024 * 1024};
        if dataset_raw.len() > dataset_limit
        {
            return Err(Error::Resource("정렬 복소 자료가 바이트 상한을 초과했습니다."));
        }
        let table = NetworkPage::decode(&dataset)?;
        let hdf5 = table.encode_hdf5(&dataset, ARTIFACT_LIMIT)?;
        let diagnostics = calculated["diagnostics"].take();
        let diagnostic_raw = canonical_bytes(&json!({"schema":"rfad.network-diagnostics/0.1","samples":diagnostics}))?;
        let rows = diagnostics.as_array().ok_or(Error::Integrity("정렬 진단 목록을 찾을 수 없습니다."))?;
        let invalid_count = rows.iter().filter(|row| row["status"] != "valid").count();
        let issues = if invalid_count == 0
        {
            json!([])
        }
        else
        {
            json!([{"code":"E_NUMERIC","message":format!("정렬 중 무효 수치 진단이 {invalid_count}개 발생했습니다. 무효 표본은 합격값이 아니며 전체 진단을 확인하십시오."),
                "details":{"invalid_diagnostic_count":invalid_count,"diagnostic_count":rows.len()}}])
        };
        let directory = format!("{path}/measurement/{id}");
        let dataset_uri = format!("{directory}/dataset.json");
        let hdf5_uri = format!("{directory}/normalized.h5");
        let diagnostic_uri = format!("{directory}/diagnostics.json");
        let data_ref = reference(&dataset_uri,&dataset_raw);
        let hdf5_ref = reference(&hdf5_uri,&hdf5);
        let diagnostic_ref = reference(&diagnostic_uri,&diagnostic_raw);
        let mut network = document["extensions"][NETWORK_LIBRARY].clone();
        if network.is_null()
        {
            network = json!({"schema":"rfad.network-library/0.1","datasets":[],"circuits":[],"assessments":[]});
        }
        if network["schema"] != "rfad.network-library/0.1"
        {
            return Err(Error::Version("지원하지 않는 네트워크 자료 버전입니다."));
        }
        let datasets = network["datasets"].as_array_mut().filter(|items| items.len() < 32)
            .ok_or(Error::Resource("자료/회로/평가 목록은 종류별 최대 32개입니다."))?;
        if datasets.iter().any(|row| row["id"] == json!(id))
        {
            return Err(Error::Conflict("정렬 자료 식별자가 중복됩니다."));
        }
        let parent = &parameters["source"]["dataset_id"];
        let inputs = datasets.iter().any(|row| row["id"] == *parent).then(|| parent.clone()).into_iter().collect::<Vec<_>>();
        datasets.push(json!({"id":id,"name":parameters["name"],"created_revision":revision,"kind":"derived",
            "dataset":data_ref,"normalized_hdf5":hdf5_ref,"diagnostics":diagnostic_ref,"raw":null,"inputs":inputs,"circuit_id":null}));
        datasets.sort_unstable_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&network)?.len() > 128 * 1024
        {
            return Err(Error::Resource("복소 자료 목록의 저장 상한을 초과했습니다."));
        }

        let stored = json!({"schema":"rfad.measurement-alignment-record/0.1","id":id,"name":parameters["name"],
            "draft_time_utc":input["draft_time_utc"],"input":parameters,"normalized_specification":specification,
            "dataset_id":id,"dataset":data_ref,"lineage":calculated["lineage"],"execution":execution,
            "host_source":engine["host_source"],"original_record":selected.artifact(),"measurement_validated":false,
            "uncertainty_propagation":"not_performed"});
        let raw = canonical_bytes(&stored)?;
        if raw.len() > ALIGNMENT_LIMIT
        {
            return Err(Error::Resource("측정 정렬 이력이 256 KiB를 초과했습니다."));
        }
        let uri = format!("{directory}/alignment.json");
        let artifact = reference(&uri,&raw);
        let entry = json!({"id":id,"name":parameters["name"],"artifact":artifact});
        let output = json!({"dataset_id":id,"record":null,"record_artifact":artifact,"descriptor":table.descriptor(&dataset),
            "page":table.page([0,0],0,201)?,"summary":{"name":parameters["name"],"data_class":"derived","measurement_validated":false},
            "context_assessment":selected.context()?,"issues":issues,"diagnostics":&rows[..rows.len().min(8)],"diagnostic_count":rows.len(),
            "diagnostics_artifact":diagnostic_ref,"diagnostics_preview_limit":8,"all_diagnostics_method":"network.diagnostics",
            "engine":{"execution":execution,"host_source":engine["host_source"]},
            "changes":[{"field":"network","label":"정렬 파생 자료","before":selected.source.label,"after":parameters["name"]}]});
        let files = BTreeMap::from([(manifest_uri,manifest),(uri,raw),(dataset_uri,dataset_raw),(hdf5_uri,hdf5),
            (diagnostic_uri,diagnostic_raw)]);
        Ok(MeasurementOutput {entry,output,network:Some(network),files})
    }
}
