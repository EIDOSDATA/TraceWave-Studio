//! @brief 같은 기록 주파수의 복소 S11과 임피던스에서 격자 쌍을 비교한다.

use super::{Project, Study, StudyCase, StudyStatus, radiation};
use crate::inspection::{Reflection, ReflectionSample, decode_reflection, reflection_impedance};
use crate::solver::RadiationObservations;
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

const ASSESSMENT: &str = "rfad.project-study-assessment/0.1";

pub(super) struct StudySamples
{
    pub reflection: Reflection,
    pub impedance: Vec<[f64; 2]>,
    pub source_assessment: Value,
    radiation: Option<RadiationObservations>,
}

struct Resonance
{
    report: Value,
    bracket: Option<[f64; 3]>,
}

impl Project
{
    /// @brief 두 완료한 인접 후보에서 기록된 정확한 주파수 행만 반환한다.
    pub(crate) fn study_sample_comparison(&self, id: Uuid, right: usize) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::Schema("현재 프로젝트의 연구를 찾을 수 없습니다."))?;
        self.verify_study_definition(study)?;
        if right == 0 || right >= study.cases.len()
        {
            return Err(Error::Schema("선택한 인접 격자 쌍이 없습니다."));
        }
        if study.specification["field_adaptive"].is_object()
        {
            return self.adaptive_sample_comparison(study,right);
        }
        let pair = &study.cases[right-1..=right];
        if pair.iter().any(|case| case.result_id.is_none())
        {
            return Err(Error::Conflict("두 격자 모두 계산이 끝나야 주파수 표본을 비교할 수 있습니다."));
        }
        let first = self.study_samples(study,&pair[0])?;
        let second = self.study_samples(study,&pair[1])?;
        let profile = &study.specification["port_profile"];
        let mut report = compare(&first,&second,profile,true)?;
        Ok(json!({"study_id":id,"source_revision":study.snapshot["revision_id"],
            "result_ids":[pair[0].result_id,pair[1].result_id],"grid_mm":[pair[0].grid_mm,pair[1].grid_mm],
            "max_s11_complex_delta":profile["max_s11_complex_delta"],
            "rows":report["frequency_rows"].take(),"pair_status":report["status"]}))
    }

    pub(super) fn seal_study_assessment(&self, study: &Study) -> Result<Value>
    {
        let data = self.build_study_assessment(study)?;
        let folder = self.solver_folder(study.id)?;
        self.seal_solver_file(&folder,"assessment.json",&canonical_bytes(&data)?)
    }

    pub(super) fn study_assessment(&self, study: &Study) -> Result<Value>
    {
        let Some(parsed) = self.read_study_assessment(study)? else
        {
            if study.state == StudyStatus::Completed
            {
                return self.build_study_assessment(study);
            }
            return Ok(Value::Null);
        };
        if study.specification["settings"]["radiation"].is_object()
        {
            if parsed["reference_radiation_budget"].is_null()
            {
                return self.build_study_assessment(study);
            }
            for case in &study.cases
            {
                self.study_samples(study,case)?;
            }
        }
        Ok(parsed)
    }

    /// @brief 게시된 판정의 해시와 당시 연구 정의 및 결과를 검사한다.
    pub(in crate::project) fn read_study_assessment(&self, study: &Study) -> Result<Option<Value>>
    {
        let Some(reference) = &study.assessment else
        {
            return Ok(None);
        };
        let bytes = self.read_artifact_reference(reference,60 * 1024)?;
        let parsed: Value = serde_json::from_slice(&bytes)?;
        let result_ids: Vec<_> = study.cases.iter().map(|case| case.result_id).collect();
        let profile = if study.specification["field_adaptive"].is_object() {super::adaptive::ASSESSMENT} else {ASSESSMENT};
        if canonical_bytes(&parsed)? != bytes || parsed["schema"] != profile || parsed["study_id"] != json!(study.id)
            || parsed["snapshot"] != study.snapshot || parsed["definition"] != study.definition
            || parsed["case_result_ids"] != json!(result_ids)
        {
            return Err(Error::Integrity("격자 판정이 원래 연구의 정의·스냅샷·실행과 다릅니다."));
        }
        Ok(Some(parsed))
    }

    fn build_study_assessment(&self, study: &Study) -> Result<Value>
    {
        let definition = self.verify_study_definition(study)?;
        let data: Vec<_> = study.cases.iter().map(|case| self.study_samples(study,case)).collect::<Result<_>>()?;
        let profile = &study.specification["port_profile"];
        let radiation_profile = &study.specification["radiation_profile"];
        let levels = |name: &str| study.specification[name]["minimum_levels"].as_u64()
            .ok_or(Error::Integrity("격자 판정 최소 수준을 봉인해야 합니다."));
        let minimum_met = data.len() as u64 >= levels("port_profile")?.max(levels("radiation_profile")?);
        let comparisons: Vec<_> = data.windows(2).enumerate().map(|(index,pair)| {
            let port = compare(&pair[0],&pair[1],profile,false)?;
            let mut row = json!({"left":index,"right":index+1,"port":port});
            if let (Some(first),Some(second)) = (&pair[0].radiation,&pair[1].radiation)
            {
                let delta = port["metrics"]["max_s11_complex_delta"].as_f64()
                    .ok_or(Error::Integrity("방사 판정에 사용한 포트 차이의 근거가 없습니다."))?;
                row["radiation"] = radiation::compare(first,second,radiation_profile,&definition["preflight_guards"][index],index,delta)?;
            }
            Ok(row)
        }).collect::<Result<_>>()?;
        let stability = comparisons.last().filter(|_| minimum_met)
            .and_then(|row| row["port"]["status"].as_str()).unwrap_or("not_established");
        let radiation_stability = if minimum_met
        {
            comparisons.last().and_then(|row| row["radiation"]["status"].as_str()).unwrap_or("not_evaluated")
        }
        else
        {
            "not_established"
        };
        let radiation_budget = data.last().and_then(|last| last.radiation.as_ref().map(|far| (last,far)))
            .map(|(last,far)| radiation::power_audit(far,&last.reflection,radiation_profile)).transpose()?;
        let result_ids: Vec<_> = study.cases.iter().map(|case| case.result_id).collect();
        let assessment = json!({"schema":ASSESSMENT,"study_id":study.id,"snapshot":study.snapshot,"definition":study.definition,
            "case_result_ids":result_ids,"scope":"mesh_axis_only","minimum_levels_met":minimum_met,"port_stability":stability,
            "radiation_mesh_stability":radiation_stability,"comparisons":comparisons,"reference_radiation_budget":radiation_budget,
            "reference_energy_closure":"not_evaluated",
            "individual_loss_stability":null,"all_axes_convergence":"not_evaluated",
            "physics_validated":false,"fabrication_validated":false,"measurement_validated":false});
        if canonical_bytes(&assessment)?.len() > 60 * 1024
        {
            return Err(Error::Resource("격자 판정의 크기가 60 KiB를 초과했습니다."));
        }
        Ok(assessment)
    }

    pub(super) fn study_samples(&self, study: &Study, case: &StudyCase) -> Result<StudySamples>
    {
        let plan = self.verify_study_case(study,case)?;
        let id = case.result_id.ok_or(Error::Conflict("완료한 격자 사례가 필요합니다."))?;
        let job = self.completed_solver_job(id)?;
        let completion = &job.events.last().ok_or(Error::Integrity("완료 사례의 게시 기록이 없습니다."))?["operation_result"];
        let network = self.verified_solver_dataset(job,completion)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let single_run = manifest["runs"].as_array().filter(|runs| runs.len() == 1)
            .ok_or(Error::Integrity("격자 연구의 단일 포트 종료 근거가 없습니다."))?;
        let stats = &single_run[0]["statistics"];
        let timesteps = stats["timesteps"].as_u64().filter(|n| *n > 0)
            .ok_or(Error::Integrity("격자 연구의 유효한 해석 반복 수가 없습니다."))?;
        if stats["state"] != "end_criterion_reached" || plan["case"]["native"]["timesteps"].as_u64().is_none_or(|limit| timesteps >= limit)
            || manifest["provenance"]["engine_sha256"] != study.runtime_identity["engine_sha256"]
            || network["frequency_hz"] != plan["case"]["native"]["frequency_hz"] || network["wave_definition"] != "power"
        {
            return Err(Error::Integrity("격자 원문의 종료·실행 환경·주파수 또는 정규화가 계획과 다릅니다."));
        }
        let reflection = decode_reflection(&network)?;
        let terminations = network["z0_ohm"].as_array().filter(|rows| rows.len() == reflection.samples.len())
            .ok_or(Error::Integrity("격자 연구의 기준 임피던스 축이 다릅니다."))?;
        let mut impedance = Vec::with_capacity(reflection.samples.len());
        for (sample,termination) in reflection.samples.iter().zip(terminations)
        {
            let r = termination[0][0].as_f64().filter(|value| value.is_finite() && *value > 0.
                && termination[0][1] == 0. && plan["case"]["native"]["ports"][0]["resistance_ohm"] == *value)
                .ok_or(Error::Integrity("격자 연구의 기준 저항이 원래 포트와 다릅니다."))?;
            let [Some(real),Some(imaginary)] = reflection_impedance(complex(sample)?,r) else
            {
                return Err(Error::Integrity("격자 연구에서 유한한 복소 임피던스가 필요합니다."));
            };
            impedance.push([real,imaginary]);
        }
        let recording = &plan["case"]["projection"]["radiation_recording"];
        let radiation = recording.is_object().then(|| self.study_radiation(id,recording)).transpose()?;
        Ok(StudySamples {reflection,impedance,radiation,source_assessment:json!({"status":"computed_unvalidated","converged":true,
            "finite_samples":true,"physics_validated":false,"termination":stats["state"],"timesteps":timesteps})})
    }
}

/// @brief 양쪽의 정확한 같은 표본에서 RC10의 복소 차이와 표본 공진 구간을 반환한다.
pub(super) fn compare(left: &StudySamples, right: &StudySamples, profile: &Value, rows: bool) -> Result<Value>
{
    let first = &left.reflection;
    let second = &right.reflection;
    if first.port_id != second.port_id || first.reference_plane != second.reference_plane || first.samples.len() < 3
        || first.samples.len() != second.samples.len() || first.samples.len() != left.impedance.len()
        || second.samples.len() != right.impedance.len()
    {
        return Err(Error::Integrity("격자 결과는 같은 포트와 기준면 및 주파수 표본 수가 필요합니다."));
    }
    let threshold = profile["max_s11_complex_delta"].as_f64()
        .ok_or(Error::Integrity("원래 연구의 복소 S11 변동 기준이 없습니다."))?;
    let resonance_limit = profile["max_resonance_relative_shift"].as_f64()
        .ok_or(Error::Integrity("원래 연구의 공진 이동 기준이 없습니다."))?;
    let mut worst_s11 = -1.;
    let mut worst_frequency = first.samples[0].frequency_hz;
    let mut worst_impedance = 0_f64;
    let mut worst_db: Option<f64> = None;
    let mut db_count = 0;
    let mut differences = Vec::new();
    for (index,(a,b)) in first.samples.iter().zip(&second.samples).enumerate()
    {
        if a.frequency_hz != b.frequency_hz
        {
            return Err(Error::Integrity("두 격자 결과가 같은 기록 주파수 표본을 사용해야 합니다."));
        }
        let s = distance(complex(a)?,complex(b)?)?;
        let impedance = distance(left.impedance[index],right.impedance[index])?;
        if s > worst_s11
        {
            worst_s11 = s;
            worst_frequency = a.frequency_hz;
        }
        worst_impedance = worst_impedance.max(impedance);
        if let (Some(a),Some(b)) = (a.magnitude_db(),b.magnitude_db())
        {
            let delta = (a-b).abs();
            worst_db = Some(worst_db.map_or(delta,|value| value.max(delta)));
            db_count += 1;
        }
        if rows
        {
            differences.push(json!({"frequency_hz":a.frequency_hz,"complex_s11_delta":s,"impedance_delta_ohm":impedance,
                "within_threshold":s <= threshold}));
        }
    }
    let left_resonance = resonance(&first.samples)?;
    let right_resonance = resonance(&second.samples)?;
    let s_passed = worst_s11 <= threshold;
    let mut resonance = json!({"left":left_resonance.report,"right":right_resonance.report,"status":"not_established",
        "sampled_relative_shift":null,"bracket_max_relative_shift":null});
    let mut status = if s_passed {"not_established"} else {"failed"};
    if let (Some([a0,a,a1]),Some([b0,b,b1])) = (left_resonance.bracket,right_resonance.bracket)
    {
        let relative = (a / b - 1.).abs();
        let bound = (a0 / b1 - 1.).abs().max((a1 / b0 - 1.).abs());
        let resonance_status = if relative > resonance_limit {"failed"} else if bound <= resonance_limit {"passed"} else {"not_established"};
        resonance["sampled_relative_shift"] = json!(relative);
        resonance["bracket_max_relative_shift"] = json!(bound);
        resonance["status"] = json!(resonance_status);
        if resonance_status == "not_established"
        {
            resonance["reason"] = json!("frequency_resolution_cannot_bound_resonance_shift");
        }
        if !s_passed || resonance_status == "failed"
        {
            status = "failed";
        }
        else if resonance_status == "passed"
        {
            status = "established";
        }
    }
    let mut report = json!({"status":status,"acceptance_profile":profile,"sample_count":first.samples.len(),
        "metrics":{"max_s11_complex_delta":worst_s11,"max_impedance_complex_delta_ohm":worst_impedance,
            "max_s11_db_delta":worst_db,"s11_db_undefined_pair_count":first.samples.len()-db_count,"worst_s11_frequency_hz":worst_frequency},
        "complex_s11_passed":s_passed,"resonance":resonance,"physics_validated":false,
        "source_assessments":[left.source_assessment,right.source_assessment]});
    if rows
    {
        report["frequency_rows"] = json!(differences);
    }
    Ok(report)
}

fn complex(sample: &ReflectionSample) -> Result<[f64; 2]>
{
    sample.value.ok_or(Error::Integrity("완료한 격자 S11에 유효한 복소 표본이 필요합니다."))
}

fn distance([ar,ai]: [f64; 2], [br,bi]: [f64; 2]) -> Result<f64>
{
    let value = (ar-br).hypot(ai-bi);
    if !value.is_finite()
    {
        return Err(Error::Resource("격자 표본의 복소 차이가 유한 범위를 벗어났습니다."));
    }
    Ok(value)
}

fn resonance(samples: &[ReflectionSample]) -> Result<Resonance>
{
    let magnitudes: Vec<_> = samples.iter().map(|sample| complex(sample).map(|[re,im]| re.hypot(im))).collect::<Result<_>>()?;
    let smallest = magnitudes.iter().copied().fold(f64::INFINITY,f64::min);
    let minima: Vec<_> = magnitudes.windows(3).enumerate().filter(|(_, triple)| triple[1] < triple[0] && triple[1] < triple[2])
        .map(|(index,_)| index+1).collect();
    if let [index] = minima.as_slice()
        && magnitudes[*index] == smallest && magnitudes.iter().filter(|&&value| value == smallest).count() == 1
    {
        let index = *index;
        let bracket = [samples[index-1].frequency_hz,samples[index].frequency_hz,samples[index+1].frequency_hz];
        return Ok(Resonance {report:json!({"status":"bracketed","frequency_hz":bracket[1],"sample_index":index,
            "bracket_hz":[bracket[0],bracket[2]],"s11_magnitude":smallest}),bracket:Some(bracket)});
    }
    let reason = if minima.len() > 1 {"multiple_local_minima"} else {"no_unique_interior_global_minimum"};
    Ok(Resonance {report:json!({"status":"not_established","reason":reason,"interior_minimum_count":minima.len()}),bracket:None})
}
