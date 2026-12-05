//! @brief 완료한 불변 openEMS 실행의 공개 파일 참조와 원래 S11 표본을 읽는다.

use super::*;
use crate::inspection::{decode_reflection, reflection_impedance};
use crate::solver::{NATIVE_PCB_PROFILE, NATIVE_REFERENCE_PROFILE, FieldMonitor, FieldPage, FieldSamples,
    RadiationObservations, RadiationPage, radiation_chart, radiation_observations};

/// @brief 실행 프로파일에 따라 봉인한 방사장과 원래 두 급전 파형의 역할을 읽는다.
fn radiation_paths(manifest: &Value) -> [&'static str; 3]
{
    if manifest["provenance"]["analysis_profile"] == NATIVE_REFERENCE_PROFILE
    {
        return ["raw/reference_nf2ff.h5", "raw/port_ut_1", "raw/port_it_1"];
    }
    ["excitation-1/pcb_nf2ff.h5", "excitation-1/port_ut_1", "excitation-1/port_it_1"]
}

struct SolverView<'a>
{
    job: &'a Job,
    operation: &'a Value,
    network: Value,
    metadata: Value,
}

struct RadiationSource<'a>
{
    snapshot: &'a Value,
    recording: Value,
    hdf: Vec<u8>,
    reference: Value,
    waveforms: [Vec<u8>; 2],
    resistance: f64,
}

pub(super) struct RadiationEvidence
{
    pub observations: RadiationObservations,
    pub reference: Value,
    pub recording: Value,
}

impl Project
{
    /// @brief 가장 최근에 게시를 확정한 해석의 공개 응답이다.
    pub(crate) fn solver_latest(&self) -> Value
    {
        let completed = self.state.jobs.values().filter(|job| matches!(job.operation, Operation::SolverRun { .. })
            && job.state() == "completed");
        let latest = match self.state.latest_solver_job
        {
            Some(id) => completed.into_iter().find(|job| job.id == id),
            None => completed.max_by_key(|job| (job.events.last().and_then(|event| event["timestamp"].as_i64()), job.id)),
        };
        let result = latest.and_then(|job| job.events.last()).and_then(|event| event.get("operation_result"));
        json!({"profile":"rfad.solver-view/0.1","job_id":latest.map(|job| job.id),"result":result})
    }

    /// @brief 게시 당시의 봉인과 선택한 결과 파일을 확인하고 가벼운 공개 참조를 반환한다.
    pub(crate) fn solver_result_open(&self, id: Uuid, selection: &str) -> Result<Value>
    {
        let view = self.solver_view(id)?;
        let mut files = Vec::new();
        for artifact in &view.job.artifacts
        {
            let role = artifact["role"].as_str().ok_or(Error::Integrity("결과 파일에 공개 역할이 필요합니다."))?;
            let selected = match selection
            {
                "all" => true,
                "normalized" => role == "normalized_result",
                "raw" => role == "raw_manifest" || role.starts_with("raw/"),
                _ => return Err(Error::Unsupported("해석 결과 선택은 all, normalized, raw를 지원합니다.")),
            };
            if selected
            {
                if !matches!(role, "normalized_result" | "raw_manifest")
                {
                    self.read_solver_output(id, artifact)?;
                }
                let mut public = artifact.clone();
                let uri = artifact["uri"].as_str().ok_or(Error::Integrity("결과 파일의 봉인 경로가 없습니다."))?;
                public["media_type"] = json!(solver_media_type(uri));
                files.push(public);
            }
        }
        Ok(json!({
            "artifact_id":id,"prepared_plan_id":view.network["provenance"]["prepared_plan_id"],
            "metadata":view.metadata,"files":files,
        }))
    }

    /// @brief 기존 방사 조회 계약으로 완료한 첫 여기의 원거리장 페이지를 읽는다.
    pub(crate) fn solver_radiation(&self, id: Uuid, page: RadiationPage) -> Result<Value>
    {
        let source = self.radiation_source(id)?;
        radiation_chart(id,source.snapshot,&source.recording,page,source.hdf,[&source.waveforms[0],&source.waveforms[1]],source.resistance)
    }

    /// @brief 저장한 변환 메타데이터와 실제 구면 표본을 연구의 원래 계획에 연결한다.
    pub(super) fn study_radiation(&self, id: Uuid, expected: &Value) -> Result<RadiationObservations>
    {
        let source = self.radiation_source(id)?;
        if source.recording != *expected
        {
            return Err(Error::Integrity("방사 연구의 원거리장 기록이 봉인한 폐곡면 계획과 다릅니다."));
        }
        radiation_observations(&source.recording,source.hdf,[&source.waveforms[0],&source.waveforms[1]],source.resistance)
    }

    fn radiation_source(&self, id: Uuid) -> Result<RadiationSource<'_>>
    {
        let view = self.solver_view(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(view.job)?)?;
        let recording = manifest.get("radiation_recording")
            .ok_or(Error::MissingArtifact("완료 결과에 봉인한 NF2FF 방사 기록이 없습니다."))?;
        let resistance = view.network["z0_ohm"][0][0][0].as_f64()
            .filter(|value| value.is_finite() && *value > 0. && view.network["z0_ohm"][0][0][1] == 0.)
            .ok_or(Error::Integrity("방사 정규화에는 원래 첫 여기의 양의 실수 기준 저항이 필요합니다."))?;
        let [field_path, voltage_path, current_path] = radiation_paths(&manifest);
        let (far, reference) = self.read_solver_raw(view.job, &manifest, field_path)?;
        let (voltage, _) = self.read_solver_raw(view.job, &manifest, voltage_path)?;
        let (current, _) = self.read_solver_raw(view.job, &manifest, current_path)?;
        Ok(RadiationSource {snapshot:&view.operation["snapshot"],recording:recording.clone(),hdf:far,reference,
            waveforms:[voltage,current],resistance})
    }

    /// @brief 각 필드와 전력 표에 필요한 실제 기록의 게시 여부를 확인한다.
    pub(super) fn solver_recordings(&self, id: Uuid) -> Result<(bool,bool)>
    {
        let job = self.completed_solver_job(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let has = |role| job.artifacts.iter().any(|artifact| artifact["role"] == role);
        let [field_path, ..] = radiation_paths(&manifest);
        Ok((manifest["field_recording"].is_object() && has("raw/excitation-1/pcb_probe_E.h5"),
            manifest["radiation_recording"].is_object() && has(&format!("raw/{field_path}"))))
    }

    /// @brief 변환이 게시된 실행의 실제 첫 여기와 원본 참조를 전력 표에 제공한다.
    pub(super) fn solver_power_metrics(&self, id: Uuid) -> Result<Option<(RadiationObservations,Value)>>
    {
        if !self.solver_recordings(id)?.1
        {
            return Ok(None);
        }
        let evidence = self.solver_radiation_evidence(id)?;
        Ok(Some((evidence.observations,evidence.reference)))
    }

    pub(super) fn solver_radiation_evidence(&self, id: Uuid) -> Result<RadiationEvidence>
    {
        let source = self.radiation_source(id)?;
        let observations = radiation_observations(&source.recording,source.hdf,[&source.waveforms[0],&source.waveforms[1]],source.resistance)?;
        Ok(RadiationEvidence {observations,reference:source.reference,recording:source.recording})
    }

    /// @brief 첫 여기의 봉인한 내부 필드와 요청 당시의 급전 근거를 조회하고 필요한 면을 적분한다.
    pub(super) fn solver_fields(&self, id: Uuid, query: FieldQuery<'_>) -> Result<Value>
    {
        let job = self.completed_solver_job(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let field = &manifest["field_recording"];
        if !field.is_object()
        {
            return match query
            {
                FieldQuery::Describe => Ok(unavailable_field()),
                FieldQuery::Page(_) => Err(Error::MissingArtifact("이 실행에는 표시할 복소 E/H 필드가 기록되지 않았습니다.")),
                FieldQuery::Flux {..} => Err(Error::Unsupported("면 적분에는 봉인된 복소 E/H 체적이 필요합니다.")),
            };
        }
        let (case, _) = self.read_solver_raw(job, &manifest, "case.json")?;
        let (settings, _) = self.read_solver_raw(job, &manifest, "settings.json")?;
        let (projection, _) = self.read_solver_raw(job, &manifest, "projection.json")?;
        let case: Value = serde_json::from_slice(&case)?;
        let settings: Value = serde_json::from_slice(&settings)?;
        let projection: Value = serde_json::from_slice(&projection)?;
        let mesh: [Vec<f64>; 3] = serde_json::from_value(case["mesh_mm"].clone())?;
        let port = &case["ports"][0];
        let port_source = &projection["ports"][0];
        if *field != projection["field_recording"] || port["id"] != port_source["id"] || port["id"].is_null()
        {
            return Err(Error::Integrity("내부 필드 계획과 여기 급전의 원래 식별자가 다릅니다."));
        }
        let mut response = json!({
            "requested_region_mm":{"x":settings["field_probe"]["x_mm"],"y":settings["field_probe"]["y_mm"],"z":settings["field_probe"]["z_mm"]},
            "drive_reference":{"analysis_plan_id":manifest["provenance"]["analysis_plan_id"],"port_id":port["id"],"port_number":1,
                "reference_plane":port["reference_plane"],"reference_impedance_ohm":port["resistance_ohm"],
                "excitation":{"kind":"gaussian","center_hz":case["gaussian_hz"][0],"width_hz":case["gaussian_hz"][1]},
                "positive_geometry_id":port_source["positive_geometry_id"],"reference_geometry_id":port_source["reference_geometry_id"]},
            "warnings":field_warnings(),"physics_validated":false,
        });
        let read = |monitor: FieldMonitor| -> Result<FieldSamples> {
            let recording = monitor.recording(field);
            if !recording.is_object()
            {
                return Err(Error::MissingArtifact("이 실행에는 선택한 전기장 또는 자기장이 기록되지 않았습니다."));
            }
            let relative = format!("excitation-1/{}", monitor.file());
            let (bytes, reference) = self.read_solver_raw(job, &manifest, &relative)?;
            FieldSamples::read(monitor, recording, &mesh, reference, bytes)
        };
        match query
        {
            FieldQuery::Describe =>
            {
                let electric = read(FieldMonitor::Electric)?;
                let mut monitors = vec![electric.describe()];
                if field["magnetic"].is_object()
                {
                    let magnetic = read(FieldMonitor::Magnetic)?;
                    if let Some(bounds) = electric.shared_flux_bounds(&magnetic)
                    {
                        response["flux_bounds_mm"] = json!(bounds);
                    }
                    monitors.push(magnetic.describe());
                    response["warnings"] = json!([field_warnings()[0],field_warnings()[1],field_warnings()[2],
                        "자기장 H는 같은 급전에서 기록한 dual Yee 성분의 원래 시간 위상을 사용합니다."]);
                }
                response["status"] = json!("available");
                response["monitors"] = json!(monitors);
                Ok(response)
            }
            FieldQuery::Page(selection) =>
            {
                let request: FieldPage = serde_json::from_value(selection.clone())?;
                let values = read(FieldMonitor::named(&request.monitor_id)?)?.page(&request, selection)?;
                merge_fields(response, values)
            }
            FieldQuery::Flux {frequency_index, surface} =>
            {
                if !field["magnetic"].is_object()
                {
                    return Err(Error::Unsupported("면 적분에는 같은 여기에서 기록한 전기장과 자기장이 필요합니다."));
                }
                let electric = read(FieldMonitor::Electric)?;
                let magnetic = read(FieldMonitor::Magnetic)?;
                let values = electric.integrate_flux(&magnetic, frequency_index, surface)?;
                response["warnings"] = json!([field_warnings()[0],"같은 급전의 native E/H 시간 위상과 성분별 Yee 좌표를 사용합니다."]);
                merge_fields(response, values)
            }
        }
    }

    /// @brief 살아 있는 프로젝트 개정과 독립된 고정 결과의 첫 포트 표시값이다.
    pub(crate) fn solver_samples(&self, id: Uuid) -> Result<Value>
    {
        let view = self.solver_view(id)?;
        let reflected = decode_reflection(&view.network)?;
        let impedance = view.network["z0_ohm"].as_array().filter(|rows| rows.len() == reflected.samples.len())
            .ok_or(Error::Integrity("기준 임피던스와 봉인한 주파수 표본 수가 다릅니다."))?;
        if reflected.samples.len() > 201
        {
            return Err(Error::Resource("공개 그래프 조회의 상한은 201개 표본입니다."));
        }
        let samples = reflected.samples.iter().zip(impedance).map(|(sample, terminations)| {
            let resistance = terminations[0][0].as_f64().filter(|value| value.is_finite() && *value > 0.0)
                .ok_or(Error::Integrity("첫 포트에 유한한 양의 기준 저항이 필요합니다."))?;
            if terminations[0][1].as_f64() != Some(0.0)
            {
                return Err(Error::Unsupported("현재 공개 임피던스 조회는 실수 기준 저항을 지원합니다."));
            }
            let (ratio, real, imaginary) = sample.value.map_or((None, None, None), |[real, imaginary]| {
                let magnitude = real.hypot(imaginary);
                let ratio = (magnitude < 1.0).then(|| (1.0 + magnitude) / (1.0 - magnitude)).and_then(finite);
                let [impedance_real,impedance_imaginary] = reflection_impedance([real,imaginary],resistance);
                (ratio, impedance_real, impedance_imaginary)
            });
            Ok(json!({"frequency_hz":sample.frequency_hz,"s11_db":sample.magnitude_db(),"vswr":ratio,
                "impedance_real_ohm":real,"impedance_imag_ohm":imaginary}))
        }).collect::<Result<Vec<_>>>()?;
        let result = json!({"profile":"rfad.solver-chart/0.1","artifact_id":id,"snapshot":view.operation["snapshot"],
            "metadata":view.metadata,"samples":samples});
        if canonical_bytes(&result)?.len() > 60 * 1024
        {
            return Err(Error::Resource("네이티브 해석 그래프가 DTO 크기 상한을 초과했습니다."));
        }
        Ok(result)
    }

    fn solver_view(&self, id: Uuid) -> Result<SolverView<'_>>
    {
        let job = self.completed_solver_job(id)?;
        let operation = job.events.last().and_then(|event| event.get("operation_result"))
            .ok_or(Error::Integrity("완료한 해석의 게시 응답이 없습니다."))?;
        let network = self.verified_solver_dataset(job, operation)?;
        let frequencies = network["frequency_hz"].as_array().ok_or(Error::Integrity("해석 결과의 주파수 축이 없습니다."))?;
        let ports = network["port_ids"].as_array().ok_or(Error::Integrity("해석 결과의 포트 축이 없습니다."))?;
        let (profile, scope) = match (operation["profile"].as_str(), ports.len())
        {
            (Some(NATIVE_REFERENCE_PROFILE), _) => (NATIVE_REFERENCE_PROFILE, "explicit_synthetic_reference"),
            (_, 1) => (NATIVE_PCB_PROFILE, "user_pcb_single_port_computed_unvalidated"),
            _ => (NATIVE_PCB_PROFILE, "user_pcb_multiport_computed_unvalidated"),
        };
        let metadata = json!({"schema":"rfad.openems-result-view/0.1","profile":profile,
            "assessment":operation["assessment"],
            "normalization":{"wave_definition":network["wave_definition"],"phasor_convention":network["phasor_convention"],
                "current_orientation":network["current_orientation"]},
            "sample_count":frequencies.len(),"port_count":ports.len(),
            "physics_scope":scope,"physics_validation_state":"not_validated"});
        Ok(SolverView {job, operation, network, metadata})
    }

    pub(super) fn completed_solver_job(&self, id: Uuid) -> Result<&Job>
    {
        self.state.jobs.values().find(|job| job.run_id == id && job.state() == "completed"
            && matches!(job.operation, Operation::SolverRun { .. }))
            .ok_or(Error::MissingArtifact("이 프로젝트에 등록된 완료 해석 결과가 없습니다."))
    }

    pub(super) fn read_solver_manifest(&self, job: &Job) -> Result<Vec<u8>>
    {
        let manifest = job.artifacts.iter().find(|artifact| artifact["role"] == "raw_manifest")
            .ok_or(Error::Integrity("완료한 해석의 원시 매니페스트가 없습니다."))?;
        self.read_solver_output(job.run_id, manifest)
    }

    pub(super) fn verified_solver_dataset(&self, job: &Job, operation: &Value) -> Result<Value>
    {
        self.read_solver_manifest(job)?;
        self.read_solver_output(job.run_id, &operation["normalized_result"])?;
        self.openems_network(job.run_id)
    }

    /// @brief 실행 매니페스트와 작업에 같은 길이와 해시가 봉인된 원시 파일을 확인한다.
    pub(super) fn read_solver_raw(&self, job: &Job, manifest: &Value, relative: &str) -> Result<(Vec<u8>, Value)>
    {
        let role = format!("raw/{relative}");
        let artifact = job.artifacts.iter().find(|artifact| artifact["role"] == role)
            .ok_or(Error::MissingArtifact("선택한 해석의 봉인 원본 파일이 없습니다."))?;
        let reference = manifest["artifacts"].as_array().and_then(|list| list.iter().find(|reference| reference["uri"] == relative))
            .ok_or(Error::Integrity("해석 원본의 파일 참조가 매니페스트에 없습니다."))?;
        if artifact["bytes"] != reference["bytes"] || artifact["sha256"] != reference["sha256"]
        {
            return Err(Error::Integrity("해석 원본의 해시와 길이가 봉인 목록과 다릅니다."));
        }
        Ok((self.read_solver_output(job.run_id, artifact)?,
            json!({"uri":artifact["uri"],"bytes":artifact["bytes"],"sha256":artifact["sha256"]})))
    }

    pub(super) fn read_solver_output(&self, run: Uuid, artifact: &Value) -> Result<Vec<u8>>
    {
        let uri = artifact["uri"].as_str().ok_or(Error::Integrity("봉인한 해석 결과의 경로가 없습니다."))?;
        crate::archive::validate_path(uri)?;
        let (owner, relative) = uri.split_once(&format!("/runs/{run}/"))
            .ok_or(Error::Integrity("봉인한 해석 결과의 실행 경로가 다릅니다."))?;
        if !owner.strip_prefix("projects/").is_some_and(|name| !name.is_empty() && !name.contains('/'))
        {
            return Err(Error::Integrity("해석 결과가 원래 프로젝트 경로에 속하지 않습니다."));
        }
        let directory = self.root.join("runs").join(run.to_string());
        let target = directory.join(relative).canonicalize().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound
            {
                return Error::MissingArtifact("봉인한 해석 파일을 찾을 수 없습니다.");
            }
            error.into()
        })?;
        if directory.canonicalize()? != directory || !target.starts_with(&directory) || !target.is_file()
        {
            return Err(Error::Integrity("해석 결과가 실제 프로젝트의 실행 폴더 밖을 가리킵니다."));
        }
        let length = artifact["bytes"].as_u64().filter(|length| (1..=16 * 1024 * 1024).contains(length))
            .ok_or(Error::Integrity("봉인한 해석 결과의 파일 크기가 올바르지 않습니다."))?;
        let bytes = read_limited(&target, 16 * 1024 * 1024)?;
        if bytes.len() as u64 != length || artifact["sha256"] != sha256(&bytes)
        {
            return Err(Error::Integrity("게시한 해석 결과의 원래 길이 또는 SHA-256이 다릅니다."));
        }
        Ok(bytes)
    }
}

pub(super) fn unavailable_field() -> Value
{
    let mut warnings = field_warnings();
    warnings.insert(0, "선택한 원본에는 지원하는 내부 복소 필드가 기록되지 않았습니다.");
    json!({"status":"unavailable","monitors":[],"warnings":warnings,"physics_validated":false})
}

fn field_warnings() -> Vec<&'static str>
{
    vec!["펄스 Fourier 원문 단위이며 연속파/실측 절대 전계가 아닙니다.",
        "원본 단면과 표본 마커는 각 성분의 실제 Yee 위치와 복소값을 표시합니다.",
        "제작과 측정 조건 및 독립 물리 정확도는 미확립 상태입니다."]
}

fn merge_fields(mut base: Value, fields: Value) -> Result<Value>
{
    let Value::Object(fields) = fields else
    {
        return Err(Error::Integrity("내부 필드 공개 조회가 필요합니다."));
    };
    base.as_object_mut().ok_or(Error::Integrity("내부 필드 공개 객체가 필요합니다."))?
        .extend(fields);
    Ok(base)
}

fn finite(value: f64) -> Option<f64>
{
    value.is_finite().then_some(value)
}

fn solver_media_type(uri: &str) -> &str
{
    match uri.rsplit('.').next()
    {
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("h5") => "application/x-hdf5",
        _ => "text/plain",
    }
}
