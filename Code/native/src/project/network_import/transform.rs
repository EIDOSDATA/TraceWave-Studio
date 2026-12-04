//! @brief 고정 복소 자료의 원래 기준을 보존하고 S/Z/Y 변환을 별도 개정 후보로 준비한다.

use super::*;
use crate::project::network_math::{CONDITION_LIMIT, RESIDUAL_LIMIT, real_references, require_basis};
use crate::project::network_math::matrix::{Diagnostic, Kind, Matrix, convert};

pub(super) fn validate_parameters(input: &Value) -> Result<()>
{
    if !has_fields(input, &["name", "dataset_id", "options"])
        || input["dataset_id"].as_str().is_none_or(|text| Uuid::parse_str(text).ok().is_none_or(|id| id.to_string() != text))
    {
        return Err(Error::Schema("변환 이름과 원래 자료의 정규 UUID 및 변환 옵션이 필요합니다."));
    }
    Ok(())
}

impl Project
{
    pub(super) fn prepare_network_transform(&self, document: &Value, parameters: &Value, base: &str)
        -> Result<Candidate<NetworkCandidate>>
    {
        if let Err(problem) = checked_name(&parameters["name"], "name")
        {
            return Ok(Err(problem));
        }
        let options = &parameters["options"];
        if options["operation"] != "convert"
        {
            return Ok(Err(Problem::new("E_UNSUPPORTED", "지원하지 않는 네트워크 변환입니다.", "options")));
        }
        if !has_fields(options, &["operation", "parameter_kind"])
        {
            return Ok(Err(Problem::new("E_SCHEMA", "변환 입력 필드가 다릅니다.", "options")));
        }
        let Some(target) = Kind::parse(&options["parameter_kind"]) else
        {
            return Ok(Err(Problem::new("E_UNSUPPORTED", "변환 종류는 S/Z/Y여야 합니다.", "options.parameter_kind")));
        };
        match self.network_transform(document,parameters,base,target)
        {
            Ok(candidate) => Ok(Ok(candidate)),
            Err(error) => Ok(Err(Problem::from_error(error,"dataset_id")?)),
        }
    }

    fn network_transform(&self, document: &Value, parameters: &Value, base: &str, target: Kind) -> Result<NetworkCandidate>
    {
        let mut library = library(document).map_err(problem_error)?;
        let input = library["datasets"].as_array().into_iter().flatten()
            .find(|row| row["id"] == parameters["dataset_id"]).ok_or(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."))?;
        let source = self.read_network_source(input)?;
        let options = &parameters["options"];
        let mut engine = json!({"name":"TraceWave Rust","version":env!("CARGO_PKG_VERSION"),"runtime_checked":true,
            "available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
        let (mut dataset, diagnostics) = converted_dataset(&source, options, target, &engine)?;
        let manifest = json!({"schema":"tracewave.native-network-transform-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"network_import.rs":sha256(include_bytes!("../network_import.rs")),
                "network_import/transform.rs":sha256(include_bytes!("transform.rs")),
                "network_math.rs":sha256(include_bytes!("../network_math.rs")),
                "network_math/matrix.rs":sha256(include_bytes!("../network_math/matrix.rs")),
                "network_page.rs":sha256(include_bytes!("../network_page.rs"))}});
        let path = self.api_path()?;
        let source_bytes = canonical_bytes(&manifest)?;
        let source_path = format!("{path}/host-calculation-sources/{}.json", sha256(&source_bytes));
        let host_source = reference(&source_path, &source_bytes);
        let execution = json!({"schema":"rfad.host-execution/0.1","operation":"network.transform",
            "input_sha256":canonical_hash(&json!({"operation":"network.transform","inputs":{"dataset":source,"options":options}}))?,
            "identity_hash":canonical_hash(&manifest)?,
            "result_hash":canonical_hash(&json!({"dataset":dataset,"diagnostics":diagnostics,"engine":engine}))?});
        dataset["provenance"]["host_execution"] = execution.clone();
        dataset["provenance"]["host_source"] = host_source.clone();
        engine["host_execution"] = execution;
        engine["host_source"] = host_source;
        engine["host_identity_hash"] = engine["host_execution"]["identity_hash"].clone();

        let encoded = canonical_bytes(&dataset)?;
        let diagnostics_bytes = canonical_bytes(&json!({"schema":"rfad.network-diagnostics/0.1","samples":diagnostics}))?;
        let ports = dataset["port_ids"].as_array().ok_or(Error::Integrity("포트 축이 없습니다."))?.len();
        let limit = if ports <= 4 {1024 * 1024} else {4 * 1024 * 1024};
        if encoded.len() > limit || diagnostics_bytes.len() > ARTIFACT_LIMIT
            || canonical_bytes(&dataset["provenance"])?.len() > 64 * 1024
        {
            return Err(Error::Resource("변환 정규 자료, 진단 또는 원본 출처의 저장 상한을 초과했습니다."));
        }
        let table = NetworkPage::decode(&dataset)?;
        let hdf5 = table.encode_hdf5(&dataset, ARTIFACT_LIMIT)?;
        let seed = canonical_hash(&json!({"base":base,"operation":"transform","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(), format!("network:{seed}").as_bytes());
        let folder = format!("{path}/network/{id}");
        let data_path = format!("{folder}/dataset.json");
        let hdf5_path = format!("{folder}/normalized.h5");
        let diagnostics_path = format!("{folder}/diagnostics.json");
        let diagnostics_reference = reference(&diagnostics_path, &diagnostics_bytes);
        let entry = json!({"id":id,"name":parameters["name"],"created_revision":self.head(),"kind":"derived",
            "dataset":reference(&data_path,&encoded),"normalized_hdf5":reference(&hdf5_path,&hdf5),"raw":null,
            "inputs":[input["id"]],"circuit_id":null,"diagnostics":diagnostics_reference});
        add_record(&mut library, "datasets", entry)?.map_err(problem_error)?;
        let files = BTreeMap::from([(source_path,source_bytes),(data_path,encoded),(hdf5_path,hdf5),
            (diagnostics_path,diagnostics_bytes)]);
        let output = json!({"record_id":id,"descriptor":table.descriptor(&dataset),"page":table.page([0,0],0,201)?,
            "assessment":null,"engine":engine,"diagnostics":&diagnostics[..diagnostics.len().min(8)],
            "diagnostic_count":diagnostics.len(),"diagnostics_artifact":diagnostics_reference,
            "diagnostics_preview_limit":8,"all_diagnostics_method":"network.diagnostics"});
        Ok(NetworkCandidate {library,output,files})
    }
}

fn converted_dataset(source: &Value, options: &Value, target: Kind, engine: &Value) -> Result<(Value, Vec<Value>)>
{
    NetworkPage::decode(source)?;
    require_basis(source)?;
    let kind = Kind::parse(&source["parameter_kind"]).ok_or(Error::Integrity("복소 자료의 원래 종류가 다릅니다."))?;
    let frequency = source["frequency_hz"].as_array().ok_or(Error::Integrity("복소 자료의 주파수 축이 없습니다."))?;
    let ports = source["port_ids"].as_array().ok_or(Error::Integrity("복소 자료의 포트 축이 없습니다."))?.len();
    let mut values = Vec::with_capacity(frequency.len());
    let mut masks = Vec::with_capacity(frequency.len());
    let mut statuses = Vec::with_capacity(frequency.len());
    let mut diagnostics = Vec::with_capacity(frequency.len());
    for (index, hz) in frequency.iter().enumerate()
    {
        let references = real_references(&source["z0_ohm"][index])?;
        let mask: Vec<Vec<bool>> = serde_json::from_value(source["valid_mask"][index].clone())?;
        let (result, diagnostic) = if mask.iter().flatten().all(|valid| *valid)
        {
            let sample: Matrix = serde_json::from_value(source["values_ri"][index].clone())?;
            convert(&sample, kind, target, &references)
        }
        else
        {
            (None, Diagnostic::missing())
        };
        let valid = result.is_some();
        values.push(result.map_or_else(|| json!(vec![vec![Value::Null;ports];ports]), |matrix| json!(matrix)));
        masks.push(vec![vec![valid;ports];ports]);
        statuses.push(vec![vec![diagnostic.status;ports];ports]);
        let mut detail = diagnostic.detail();
        detail["frequency_hz"] = hz.clone();
        diagnostics.push(detail);
    }
    let mut dataset = source.clone();
    dataset["parameter_kind"] = json!(target.tag());
    dataset["unit"] = json!(target.unit());
    dataset["values_ri"] = Value::Array(values);
    dataset["valid_mask"] = json!(masks);
    dataset["sample_status"] = json!(statuses);
    dataset["sample_origin"] = json!(vec!["derived";frequency.len()]);
    append_network_operation(&mut dataset, source, options, engine)?;
    Ok((dataset, diagnostics))
}
