//! @brief 완료한 불변 openEMS 실행의 공개 파일 참조와 원래 S11 표본을 읽는다.

use super::*;
use crate::inspection::decode_reflection;
use crate::solver::{NATIVE_PCB_PROFILE, RadiationPage, radiation_chart};

struct SolverView<'a>
{
    job: &'a Job,
    operation: &'a Value,
    network: Value,
    metadata: Value,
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
        let view = self.solver_view(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(view.job)?)?;
        let recording = manifest.get("radiation_recording")
            .ok_or(Error::MissingArtifact("완료 결과에 봉인한 NF2FF 방사 기록이 없습니다."))?;
        let references = manifest["artifacts"].as_array().ok_or(Error::Integrity("방사 원본의 봉인 목록이 필요합니다."))?;
        let read_raw = |name: &str| -> Result<Vec<u8>> {
            let relative = format!("excitation-1/{name}");
            let role = format!("raw/{relative}");
            let artifact = view.job.artifacts.iter().find(|artifact| artifact["role"] == role)
                .ok_or(Error::MissingArtifact("첫 여기에 해당하는 봉인한 방사 원본이 없습니다."))?;
            let reference = references.iter().find(|reference| reference["uri"] == relative)
                .ok_or(Error::Integrity("방사 원본의 파일 참조가 매니페스트에 없습니다."))?;
            if artifact["bytes"] != reference["bytes"] || artifact["sha256"] != reference["sha256"]
            {
                return Err(Error::Integrity("방사 원본의 봉인 해시와 파일 길이가 매니페스트와 다릅니다."));
            }
            self.read_solver_output(id, artifact)
        };
        let resistance = view.network["z0_ohm"][0][0][0].as_f64()
            .filter(|value| value.is_finite() && *value > 0. && view.network["z0_ohm"][0][0][1] == 0.)
            .ok_or(Error::Integrity("방사 정규화에는 원래 첫 여기의 양의 실수 기준 저항이 필요합니다."))?;
        let far = read_raw("pcb_nf2ff.h5")?;
        let voltage = read_raw("port_ut_1")?;
        let current = read_raw("port_it_1")?;
        radiation_chart(id, &view.operation["snapshot"], recording, page, far, [&voltage,&current], resistance)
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
                let denominator = (1.0 - real).powi(2) + imaginary.powi(2);
                let impedance_real = if denominator > 0.0 { finite(resistance * (1.0 - magnitude.powi(2)) / denominator) } else { None };
                let impedance_imaginary = if denominator > 0.0 { finite(resistance * 2.0 * imaginary / denominator) } else { None };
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
        let metadata = json!({"schema":"rfad.openems-result-view/0.1","profile":NATIVE_PCB_PROFILE,
            "assessment":operation["assessment"],
            "normalization":{"wave_definition":network["wave_definition"],"phasor_convention":network["phasor_convention"],
                "current_orientation":network["current_orientation"]},
            "sample_count":frequencies.len(),"port_count":ports.len(),
            "physics_scope":"user_pcb_multiport_computed_unvalidated","physics_validation_state":"not_validated"});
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

    fn read_solver_output(&self, run: Uuid, artifact: &Value) -> Result<Vec<u8>>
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
