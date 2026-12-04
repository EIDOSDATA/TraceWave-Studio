//! @brief 원래 1포트 부하에 이상 RLC를 결합하고 각 직접 표본의 수치와 전력 수지를 기록한다.

use super::*;
use crate::project::network_math::{Complex, ONE, CONDITION_LIMIT, MINIMUM_SINGULAR, RESIDUAL_LIMIT,
    add, divide, divide_real, magnitude, multiply_real, product, real_references, require_basis, subtract};
use std::f64::consts::TAU;

const POWER_TOLERANCE: f64 = 1e-8;

struct Coupled
{
    dataset: Value,
    converted_load: Option<Value>,
    diagnostics: Vec<Value>,
}

enum Impedance
{
    Finite(Complex),
    Open,
    Short,
    Nonfinite,
}

impl Project
{
    pub(in crate::project::network_import) fn prepare_circuit_application(
        &self, document: &Value, parameters: &Value, base: &str,
    ) -> Result<Candidate<NetworkCandidate>>
    {
        if let Err(problem) = checked_name(&parameters["name"], "name")
        {
            return Ok(Err(problem));
        }
        match self.circuit_application(document, parameters, base)
        {
            Ok(candidate) => Ok(Ok(candidate)),
            Err(error) =>
            {
                let (code, message) = match error
                {
                    Error::Schema(message) => ("E_SCHEMA", message),
                    Error::Conflict(message) => ("E_CONFLICT", message),
                    Error::Integrity(message) => ("E_HASH", message),
                    Error::MissingArtifact(message) => ("E_MISSING_ARTIFACT", message),
                    Error::Version(message) => ("E_VERSION", message),
                    Error::Resource(message) => ("E_RESOURCE", message),
                    Error::Unit(message) => ("E_UNIT", message),
                    Error::Unsupported(message) => ("E_UNSUPPORTED", message),
                    error => return Err(error),
                };
                Ok(Err(Problem::new(code, message, "circuit")))
            }
        }
    }

    fn circuit_application(&self, document: &Value, parameters: &Value, base: &str) -> Result<NetworkCandidate>
    {
        let mut library = library(document).map_err(problem_error)?;
        let input = library["datasets"].as_array().into_iter().flatten()
            .find(|row| row["id"] == parameters["dataset_id"]).ok_or(Error::Conflict("현재 개정에 선택한 부하가 없습니다."))?;
        let circuit = library["circuits"].as_array().into_iter().flatten()
            .find(|row| row["id"] == parameters["circuit_id"]).ok_or(Error::Conflict("현재 개정에 선택한 회로 정의가 없습니다."))?;
        let definition = &circuit["definition"];
        validate_definition(definition).map_err(problem_error)?;
        let path = self.api_path()?;
        let prefix = format!("{path}/");
        for field in ["dataset", "normalized_hdf5", "raw", "diagnostics"]
        {
            if !input[field].is_null() && input[field]["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
            {
                return Err(Error::Integrity("결합할 부하 원문이 현재 프로젝트에 속하지 않습니다."));
            }
        }
        let source = self.assessment_input_artifact(&input["dataset"], 4 * 1024 * 1024)?;
        if is_native_projection(input)
        {
            self.verify_native_solver_projection(input, &source)?;
        }
        let calculation = json!({"name":"tracewave-native-ideal-rlc","version":env!("CARGO_PKG_VERSION"),
            "runtime_checked":true,"available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
        let Coupled {mut dataset, converted_load, diagnostics} = couple(&source, definition, &calculation)?;
        let (host, mut files) = self.circuit_sources()?;
        let request = json!({"operation":"network.circuit","inputs":{"dataset":source,"circuit":definition}});
        let output_hash = canonical_hash(&json!({"dataset":dataset,"diagnostics":diagnostics,"engine":calculation,
            "converted_load":converted_load}))?;
        let execution = json!({"schema":"rfad.host-execution/0.1","operation":"network.circuit",
            "input_sha256":canonical_hash(&request)?,"identity_hash":host["host_identity_hash"],"result_hash":output_hash});
        dataset["provenance"]["host_execution"] = execution.clone();
        dataset["provenance"]["host_source"] = host["host_source"].clone();
        let (encoded, diagnostic_bytes) = (canonical_bytes(&dataset)?,
            canonical_bytes(&json!({"schema":"rfad.network-diagnostics/0.1","samples":diagnostics}))?);
        if encoded.len() > 1024 * 1024 || diagnostic_bytes.len() > ARTIFACT_LIMIT
            || canonical_bytes(&dataset["provenance"])?.len() > 64 * 1024
        {
            return Err(Error::Resource("결합 정규 자료, 진단 또는 원본 출처의 저장 상한을 초과했습니다."));
        }
        let table = NetworkPage::decode(&dataset)?;
        let hdf5 = table.encode_hdf5(&dataset, ARTIFACT_LIMIT)?;
        let seed = canonical_hash(&json!({"base":base,"operation":"circuit_apply","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(), format!("network:{seed}").as_bytes());
        let folder = format!("{path}/network/{id}");
        let data_path = format!("{folder}/dataset.json");
        let hdf5_path = format!("{folder}/normalized.h5");
        let diagnostics_path = format!("{folder}/diagnostics.json");
        let diagnostics_reference = reference(&diagnostics_path, &diagnostic_bytes);
        let entry = json!({"id":id,"name":parameters["name"],"created_revision":self.head(),"kind":"derived",
            "dataset":reference(&data_path,&encoded),"normalized_hdf5":reference(&hdf5_path,&hdf5),
            "raw":null,"inputs":[input["id"]],"circuit_id":circuit["id"],"diagnostics":diagnostics_reference});
        add_record(&mut library, "datasets", entry)?.map_err(problem_error)?;
        files.extend([(data_path, encoded), (hdf5_path, hdf5), (diagnostics_path, diagnostic_bytes)]);
        let mut engine = host;
        engine.as_object_mut().expect("계산 근거 객체가 필요합니다.")
            .extend(calculation.as_object().expect("수치 엔진 객체가 필요합니다.").clone());
        engine["host_execution"] = execution;
        let load_page = converted_load.as_ref().map(|load| NetworkPage::decode(load)?.page([0, 0], 0, 201)).transpose()?;
        let output = json!({"record_id":id,"descriptor":table.descriptor(&dataset),"page":table.page([0,0],0,201)?,
            "assessment":null,"engine":engine,"matching_conditions":dataset["provenance"]["matching_conditions"],
            "load_page":load_page,"diagnostics":&diagnostics[..diagnostics.len().min(8)],"diagnostic_count":diagnostics.len(),
            "diagnostics_artifact":diagnostics_reference,"diagnostics_preview_limit":8,"all_diagnostics_method":"network.diagnostics",
            "power_budget_preview":diagnostics.iter().take(201).map(|row| row["power_budget"].clone()).collect::<Vec<_>>()});
        Ok(NetworkCandidate {library, output, files})
    }
}

fn couple(source: &Value, definition: &Value, engine: &Value) -> Result<Coupled>
{
    NetworkPage::decode(source)?;
    if source["port_ids"].as_array().is_none_or(|ports| ports.len() != 1)
        || !matches!(source["parameter_kind"].as_str(), Some("S" | "Z"))
    {
        return Err(Error::Unsupported("외부 RLC는 1포트 복소 S 또는 Z 부하를 지원합니다."));
    }
    require_basis(source)?;
    let sign = match source["phasor_convention"].as_str()
    {
        Some("exp(+j*omega*t)") => 1.0,
        Some("exp(-j*omega*t)") => -1.0,
        _ => return Err(Error::Unsupported("RLC 결합에는 시간/위상 부호 규약이 필요합니다.")),
    };
    if definition["input_reference_plane"].is_null() || definition["load_reference_plane"] != source["reference_planes"][0]
    {
        return Err(Error::Conflict("회로 입력 기준면과 원본과 같은 부하 기준면을 명시하십시오."));
    }
    let elements = definition["elements"].as_array().ok_or(Error::Integrity("결합 회로의 원래 요소가 없습니다."))?;
    if elements.iter().any(|row| row["state"] == "connected" && row["value"]["value_si"].is_null())
    {
        return Err(Error::Conflict("연결 소자의 값이 미정입니다."));
    }
    let axis = source["frequency_hz"].as_array().ok_or(Error::Integrity("부하의 원래 주파수 축이 없습니다."))?;
    let frequencies = axis.iter().map(|value| value.as_f64().ok_or(Error::Integrity("부하의 주파수 수치가 없습니다.")))
        .collect::<Result<Vec<_>>>()?;
    let references = (0..axis.len()).map(|index| {
        let rows = &source["z0_ohm"];
        let row = rows.as_array().and_then(|rows| rows.get(index)).unwrap_or(&Value::Null);
        let values = real_references(row)?;
        values.first().copied().ok_or(Error::Integrity("부하 포트의 기준 임피던스가 없습니다."))
    }).collect::<Result<Vec<_>>>()?;
    let conversion = if source["parameter_kind"] == "Z"
    {
        let rows = frequencies.iter().zip(&references).enumerate().map(|(index, (&hz, &z0))| {
            let sample = load_value(source, index)?;
            let (value, mut diagnostic) = convert_z(sample, z0);
            diagnostic["frequency_hz"] = json!(hz);
            Ok((value, diagnostic))
        }).collect::<Result<Vec<_>>>()?;
        let output = derived(source, &rows, json!({"operation":"convert","parameter_kind":"S"}), engine)?;
        Some((output, rows))
    }
    else
    {
        None
    };
    let load = conversion.as_ref().map_or(source, |(converted, _)| converted);
    let rows = frequencies.iter().zip(&references).enumerate().map(|(index, (&hz, &z0))| {
        let (value, mut diagnostic) = match load_value(load, index)?
        {
            Some(sample) => connect(sample, elements, hz, z0, sign),
            None => rejected(&load["sample_status"][index][0][0], Vec::new()),
        };
        diagnostic["frequency_hz"] = json!(hz);
        if let Some((_, rows)) = &conversion
        {
            diagnostic["load_conversion"] = rows[index].1.clone();
        }
        Ok((value, diagnostic))
    }).collect::<Result<Vec<_>>>()?;
    let options = json!({"operation":"ideal_rlc","definition_hash":canonical_hash(definition)?,"definition":definition,
        "field_metrics_carried":false,"actual_component_parasitics":"not_supplied"});
    let mut dataset = derived(load, &rows, options, engine)?;
    dataset["reference_planes"] = json!([definition["input_reference_plane"]]);
    dataset["provenance"]["matching_conditions"] = json!({"source_kind":source["parameter_kind"],"source_hash":canonical_hash(source)?,
        "load_reference_plane":definition["load_reference_plane"],"input_reference_plane":definition["input_reference_plane"],
        "power_basis":"unit_incident_power_at_each_input","loss_model":"ideal_rlc_only"});
    Ok(Coupled {dataset, converted_load:conversion.map(|(load, _)| load),
        diagnostics:rows.into_iter().map(|(_, diagnostic)| diagnostic).collect()})
}

fn load_value(data: &Value, index: usize) -> Result<Option<Complex>>
{
    if data["valid_mask"][index][0][0] == true
    {
        return serde_json::from_value(data["values_ri"][index][0][0].clone()).map(Some).map_err(Into::into);
    }
    Ok(None)
}

fn derived(source: &Value, rows: &[(Option<Complex>, Value)], options: Value, engine: &Value) -> Result<Value>
{
    let mut result = source.clone();
    result["parameter_kind"] = json!("S");
    result["unit"] = json!("1");
    result["values_ri"] = json!(rows.iter().map(|(value, _)| [[value]]).collect::<Vec<_>>());
    result["valid_mask"] = json!(rows.iter().map(|(value, _)| [[value.is_some()]]).collect::<Vec<_>>());
    result["sample_status"] = json!(rows.iter().map(|(_, diagnostic)| [[&diagnostic["status"]]]).collect::<Vec<_>>());
    result["sample_origin"] = json!(vec!["derived"; rows.len()]);
    let provenance = result["provenance"].as_object_mut().ok_or(Error::Integrity("복소 자료의 원래 출처가 없습니다."))?;
    let operations = provenance.entry("network_operations").or_insert_with(|| json!([])).as_array_mut()
        .filter(|entries| entries.len() < 32).ok_or(Error::Resource("파생 연산의 출처 상한을 초과했습니다."))?;
    operations.push(json!({"input_hash":canonical_hash(source)?,"options":options,"engine":engine,
        "source_sample_origin":source["sample_origin"]}));
    Ok(result)
}

fn convert_z(sample: Option<Complex>, z0: f64) -> (Option<Complex>, Value)
{
    let failed = |state, condition| (None, json!({"status":state,"condition_number":condition,"relative_residual":null}));
    let Some(input) = sample else
    {
        return failed("missing", None);
    };
    let reference = [z0, 0.0];
    let divisor = add(input, reference);
    let strength = magnitude(divisor);
    if !strength.is_finite()
    {
        return failed("nonfinite", None);
    }
    if strength == 0.0
    {
        return failed("singular", None);
    }
    if strength <= MINIMUM_SINGULAR
    {
        return failed("ill_conditioned", Some(1.0));
    }
    let reflection = divide(subtract(input, reference), divisor);
    let right = add(ONE, reflection);
    let left = product(subtract(ONE, reflection), divide_real(input, z0));
    let residual = magnitude(subtract(left, right)) / magnitude(right).max(1e-300);
    if !finite(reflection) || !residual.is_finite()
    {
        return failed("nonfinite", Some(1.0));
    }
    let passed = residual <= RESIDUAL_LIMIT;
    (passed.then_some(reflection), json!({"status":if passed {"valid"} else {"ill_conditioned"},
        "condition_number":1.0,"relative_residual":residual}))
}

fn connect(original: Complex, elements: &[Value], frequency: f64, z0: f64, sign: f64) -> (Option<Complex>, Value)
{
    let mut reflection = original;
    let mut delivered = passive_power(magnitude(original));
    let mut reports = Vec::with_capacity(elements.len());
    for element in elements.iter().rev()
    {
        let series = element["connection"] == "series";
        let mut row = json!({"id":element["id"],"condition_number":null,"relative_residual":null});
        match impedance(element, frequency, sign)
        {
            Impedance::Nonfinite =>
            {
                row["status"] = json!("nonfinite");
                reports.push(row);
                return rejected(&json!("nonfinite"), reports);
            }
            Impedance::Open =>
            {
                row["status"] = json!("open");
                if series
                {
                    reflection = ONE;
                    delivered = Some(0.0);
                }
            }
            Impedance::Short =>
            {
                row["status"] = json!("short");
                if !series
                {
                    reflection = [-1.0, 0.0];
                    delivered = Some(0.0);
                }
            }
            Impedance::Finite(value) =>
            {
                match cascade(value, series, z0, reflection, &mut row)
                {
                    Ok((result, forward)) =>
                    {
                        reflection = result;
                        delivered = delivered.map(|power| power * (forward * forward));
                        row["status"] = json!("valid");
                    }
                    Err(state) =>
                    {
                        row["status"] = json!(state);
                        reports.push(row);
                        return rejected(&json!(state), reports);
                    }
                }
            }
        }
        reports.push(row);
    }
    (Some(reflection), json!({"status":"valid","elements":reports,"power_budget":budget(original, reflection, delivered)}))
}

fn impedance(element: &Value, frequency: f64, sign: f64) -> Impedance
{
    match element["state"].as_str()
    {
        Some("open" | "dnp") => return Impedance::Open,
        Some("short") => return Impedance::Short,
        _ => (),
    }
    let Some(value) = element["value"]["value_si"].as_f64() else
    {
        return Impedance::Nonfinite;
    };
    if element["kind"] == "R"
    {
        return Impedance::Finite([value, 0.0]);
    }
    let inductive = element["kind"] == "L";
    if frequency == 0.0
    {
        return if inductive { Impedance::Short } else { Impedance::Open };
    }
    let angular = TAU * frequency * value;
    if !angular.is_finite() || angular == 0.0
    {
        return Impedance::Nonfinite;
    }
    let reactance = if inductive { sign * angular } else { -sign / angular };
    if !reactance.is_finite() || reactance == 0.0
    {
        return Impedance::Nonfinite;
    }
    Impedance::Finite([0.0, reactance])
}

fn cascade(value: Complex, series: bool, z0: f64, load: Complex, row: &mut Value)
    -> std::result::Result<(Complex, f64), &'static str>
{
    let (numerator, thru, sum) = if series
    {
        let reference = [2.0 * z0, 0.0];
        (value, reference, add(reference, value))
    }
    else
    {
        let admittance = multiply_real(divide(ONE, value), z0);
        (multiply_real(admittance, -1.0), [2.0, 0.0], add([2.0, 0.0], admittance))
    };
    if !finite(sum)
    {
        return Err("nonfinite");
    }
    let reflected = divide(numerator, sum);
    let transmitted = divide(thru, sum);
    if !finite(reflected) || !finite(transmitted)
    {
        return Err("nonfinite");
    }
    let returned = product(reflected, load);
    let denominator = subtract(ONE, returned);
    let distance = magnitude(denominator);
    if distance == 0.0
    {
        return Err("singular");
    }
    let condition = (1.0 + magnitude(returned)) / distance;
    row["condition_number"] = json!(condition.is_finite().then_some(condition));
    if !condition.is_finite() || condition >= CONDITION_LIMIT
    {
        return Err("ill_conditioned");
    }
    let forward = divide(transmitted, denominator);
    let result = add(reflected, product(transmitted, product(load, forward)));
    let expected = product(product(transmitted, transmitted), load);
    let residual = magnitude(subtract(product(subtract(result, reflected), denominator), expected)) / magnitude(expected).max(1.0);
    if !finite(result) || !residual.is_finite()
    {
        return Err("nonfinite");
    }
    row["relative_residual"] = json!(residual);
    if residual > RESIDUAL_LIMIT
    {
        return Err("ill_conditioned");
    }
    Ok((result, magnitude(forward)))
}

fn budget(original: Complex, reflection: Complex, delivered: Option<f64>) -> Value
{
    let reflected = magnitude(reflection);
    if let (Some(before),Some(after),Some(load)) = (passive_power(magnitude(original)),passive_power(reflected),
        delivered.filter(|value| value.is_finite()))
    {
        let loss = after - load;
        if loss >= -POWER_TOLERANCE
        {
            return json!({"status":"valid","before_load_fraction":before,"after_load_fraction":after.min(load),
                "after_reflected_fraction":(reflected * reflected).min(1.0),"ideal_circuit_loss_fraction":loss.max(0.0)});
        }
    }
    json!({"status":"active_or_unresolved","before_load_fraction":null,"after_load_fraction":null,
        "after_reflected_fraction":null,"ideal_circuit_loss_fraction":null})
}

fn passive_power(magnitude: f64) -> Option<f64>
{
    (magnitude <= 1.0 + POWER_TOLERANCE).then(|| (1.0 - magnitude * magnitude).max(0.0))
}

fn finite(value: Complex) -> bool
{
    value.into_iter().all(f64::is_finite)
}

fn rejected(state: &Value, elements: Vec<Value>) -> (Option<Complex>, Value)
{
    (None, json!({"status":state,"elements":elements}))
}
