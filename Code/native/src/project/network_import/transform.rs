//! @brief 고정 복소 자료의 행렬 변환과 기준면 이동을 별도 개정 후보로 준비한다.

mod shift;
mod fixture;
mod time_gate;

use super::*;
use crate::project::network_math::{CONDITION_LIMIT, RESIDUAL_LIMIT, Complex, real_references, require_basis};
use crate::project::network_math::matrix::{Diagnostic, Kind, Matrix, convert, renormalize};

enum Conversion
{
    To(Kind),
    Renormalize,
}

enum Operation
{
    Matrix(Conversion),
    ShiftPlane,
    DeembedFixtures,
    TimeGate,
}

impl Operation
{
    fn parse(options: &Value) -> Candidate<Self>
    {
        let schema = || Problem::new("E_SCHEMA", "변환 입력 필드가 다릅니다.", "options");
        let unsupported = || Problem::new("E_UNSUPPORTED", "지원하지 않는 네트워크 변환입니다.", "options");
        match options["operation"].as_str()
        {
            Some("convert") =>
            {
                if !has_fields(options, &["operation", "parameter_kind"])
                {
                    return Err(schema());
                }
                Kind::parse(&options["parameter_kind"]).map(|kind| Self::Matrix(Conversion::To(kind)))
                    .ok_or(Problem::new("E_UNSUPPORTED", "변환 종류는 S/Z/Y여야 합니다.", "options"))
            }
            Some("renormalize") =>
            {
                if !has_fields(options, &["operation", "z0_ohm"]) && !has_fields(options, &["operation", "reference"])
                {
                    return Err(schema());
                }
                Ok(Self::Matrix(Conversion::Renormalize))
            }
            Some("shift_plane") => Ok(Self::ShiftPlane),
            Some("deembed_fixtures") =>
            {
                if !has_fields(options,&["operation","left_id","right_id"]) || ["left_id","right_id"].iter().any(|key| {
                    options[*key].as_str().is_none_or(|text| Uuid::parse_str(text).ok().is_none_or(|id| id.to_string() != text))
                })
                {
                    return Err(schema());
                }
                Ok(Self::DeembedFixtures)
            }
            Some("time_gate") => Ok(Self::TimeGate),
            _ => Err(unsupported()),
        }
    }
}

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
        let operation = match Operation::parse(&parameters["options"])
        {
            Ok(operation) => operation,
            Err(problem) => return Ok(Err(problem)),
        };
        match self.network_transform(document,parameters,base,operation)
        {
            Ok(candidate) => Ok(Ok(candidate)),
            Err(error) => Ok(Err(Problem::from_error(error,"dataset_id")?)),
        }
    }

    fn network_transform(&self, document: &Value, parameters: &Value, base: &str, operation: Operation)
        -> Result<NetworkCandidate>
    {
        let mut library = library(document).map_err(problem_error)?;
        let input = library["datasets"].as_array().into_iter().flatten()
            .find(|row| row["id"] == parameters["dataset_id"]).ok_or(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."))?;
        let source = self.read_network_source(input)?;
        let options = &parameters["options"];
        let mut inputs = vec![input["id"].clone()];
        let mut calculation_options = None;
        let (mut dataset,diagnostics,mut engine) = match operation
        {
            Operation::Matrix(conversion) =>
            {
                let engine = json!({"name":"TraceWave Rust","version":env!("CARGO_PKG_VERSION"),"runtime_checked":true,
                    "available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
                let (data,diagnostics) = converted_dataset(&source,options,conversion,&engine)?;
                (data,diagnostics,engine)
            }
            Operation::ShiftPlane => shift::run(&source,options)?,
            Operation::TimeGate => time_gate::run(&source,options)?,
            Operation::DeembedFixtures =>
            {
                let resolved = fixture::resolve(self,&library,&input["id"],options)?;
                let result = fixture::run(&source,&resolved)?;
                inputs.extend([resolved["fixture_ids"]["left"].clone(),resolved["fixture_ids"]["right"].clone()]);
                calculation_options = Some(resolved);
                result
            }
        };
        let manifest = json!({"schema":"tracewave.native-network-transform-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"network_import.rs":sha256(include_bytes!("../network_import.rs")),
                "network_import/transform.rs":sha256(include_bytes!("transform.rs")),
                "network_import/transform/shift.rs":sha256(include_bytes!("transform/shift.rs")),
                "network_import/transform/shift/forms.rs":sha256(include_bytes!("transform/shift/forms.rs")),
                "network_import/transform/fixture.rs":sha256(include_bytes!("transform/fixture.rs")),
                "network_import/transform/time_gate.rs":sha256(include_bytes!("transform/time_gate.rs")),
                "network_import/quantity.rs":sha256(include_bytes!("quantity.rs")),
                "network_math.rs":sha256(include_bytes!("../network_math.rs")),
                "network_math/matrix.rs":sha256(include_bytes!("../network_math/matrix.rs")),
                "network_math/matrix/fixtures.rs":sha256(include_bytes!("../network_math/matrix/fixtures.rs")),
                "network_page.rs":sha256(include_bytes!("../network_page.rs")),
                "Cargo.lock":sha256(include_bytes!("../../../Cargo.lock"))}});
        let path = self.api_path()?;
        let source_bytes = canonical_bytes(&manifest)?;
        let source_path = format!("{path}/host-calculation-sources/{}.json", sha256(&source_bytes));
        let host_source = reference(&source_path, &source_bytes);
        let execution = json!({"schema":"rfad.host-execution/0.1","operation":"network.transform",
            "input_sha256":canonical_hash(&json!({"operation":"network.transform","inputs":{
                "dataset":source,"options":calculation_options.as_ref().unwrap_or(options)}}))?,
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
            "inputs":inputs,"circuit_id":null,"diagnostics":diagnostics_reference});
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

fn converted_dataset(source: &Value, options: &Value, conversion: Conversion, engine: &Value) -> Result<(Value, Vec<Value>)>
{
    NetworkPage::decode(source)?;
    require_basis(source)?;
    let kind = Kind::parse(&source["parameter_kind"]).ok_or(Error::Integrity("복소 자료의 원래 종류가 다릅니다."))?;
    let frequency = source["frequency_hz"].as_array().ok_or(Error::Integrity("복소 자료의 주파수 축이 없습니다."))?;
    let ports = source["port_ids"].as_array().ok_or(Error::Integrity("복소 자료의 포트 축이 없습니다."))?.len();
    let (target, normalized, quantity) = match conversion
    {
        Conversion::To(target) => (target, None, None),
        Conversion::Renormalize =>
        {
            if kind != Kind::Scattering
            {
                return Err(Error::Unsupported("Z0를 재정규화할 원본은 S 자료여야 합니다."));
            }
            let (rows, quantity) = normalization_references(options, frequency.len(), ports)?;
            (Kind::Scattering, Some(json!({"operation":"renormalize","z0_ohm":rows})), quantity)
        }
    };
    let next_references = normalized.as_ref().map(|value| &value["z0_ohm"]);
    let mut values = Vec::with_capacity(frequency.len());
    let mut masks = Vec::with_capacity(frequency.len());
    let mut statuses = Vec::with_capacity(frequency.len());
    let mut diagnostics = Vec::with_capacity(frequency.len());
    for (index, hz) in frequency.iter().enumerate()
    {
        let old = real_references(&source["z0_ohm"][index])?;
        let new = next_references.map(|rows| real_references(&rows[index])).transpose()?;
        let mask: Vec<Vec<bool>> = serde_json::from_value(source["valid_mask"][index].clone())?;
        let (result, mut diagnostic) = if mask.iter().flatten().all(|valid| *valid)
        {
            let sample: Matrix = serde_json::from_value(source["values_ri"][index].clone())?;
            if let Some(new) = new
            {
                renormalize(&sample, &old, &new)
            }
            else
            {
                let (result, diagnostic) = convert(&sample, kind, target, &old);
                (result, diagnostic.detail())
            }
        }
        else
        {
            (None, Diagnostic::missing().detail())
        };
        let valid = result.is_some();
        let status = diagnostic["status"].as_str().ok_or(Error::Integrity("변환 표본의 상태가 없습니다."))?;
        values.push(result.map_or_else(|| json!(vec![vec![Value::Null;ports];ports]), |matrix| json!(matrix)));
        masks.push(vec![vec![valid;ports];ports]);
        statuses.push(json!(vec![vec![status;ports];ports]));
        diagnostic["frequency_hz"] = hz.clone();
        diagnostics.push(diagnostic);
    }
    let mut dataset = source.clone();
    dataset["parameter_kind"] = json!(target.tag());
    dataset["unit"] = json!(target.unit());
    dataset["values_ri"] = Value::Array(values);
    dataset["valid_mask"] = json!(masks);
    dataset["sample_status"] = Value::Array(statuses);
    dataset["sample_origin"] = json!(vec!["derived";frequency.len()]);
    if let Some(rows) = next_references
    {
        dataset["z0_ohm"] = rows.clone();
    }
    let lineage = append_network_operation(&mut dataset, source, normalized.as_ref().unwrap_or(options), engine)?;
    if let Some(quantity) = quantity
    {
        lineage["original_options"] = options.clone();
        lineage["reference_quantity"] = quantity;
    }
    Ok((dataset, diagnostics))
}

/// @brief 원래 수량 또는 명시한 주파수×포트 배열을 읽어 새 기준 배열을 확보한다.
fn normalization_references(options: &Value, count: usize, ports: usize) -> Result<(Value, Option<Value>)>
{
    if let Some(input) = options.get("reference")
    {
        let quantity = quantity::input(input, Some("impedance")).map_err(problem_error)?;
        let reference = quantity["value_si"].as_f64().filter(|value| *value > 0.0)
            .ok_or(Error::Unit("정규화에는 명시한 양의 기준 임피던스가 필요합니다."))?;
        return Ok((json!(vec![vec![[reference,0.0];ports];count]), Some(quantity)));
    }
    let references = &options["z0_ohm"];
    let shape = Error::Schema("기준 임피던스는 주파수와 포트마다 실수부·허수부 쌍으로 지정해야 합니다.");
    let rows: Option<Vec<Vec<Option<Complex>>>> = serde_json::from_value(references.clone()).map_err(|_| shape)?;
    if rows.is_some_and(|rows| rows.len() != count || rows.iter().any(|row| row.len() != ports))
    {
        return Err(Error::Schema("기준 임피던스의 주파수 및 포트 수가 원본과 다릅니다."));
    }
    Ok((references.clone(), None))
}
