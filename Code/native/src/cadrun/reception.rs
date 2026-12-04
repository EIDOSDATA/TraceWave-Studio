//! @brief 원래 CAD 출력을 보존하고 별도 OCCT 재수신 증거만 봉인한다.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct StepSource
{
    pub snapshot: Value,
    pub document: Value,
    pub purpose: CadPurpose,
    pub binding: Value,
    pub files: [Vec<u8>; 2],
}

impl CadTask
{
    /// @brief 새 reader가 원본과 동일한 STEP 및 B-rep를 읽었는지 검사한다.
    pub(super) fn publish_verification(&self, root: &Path, project_path: &str, binding: &Value) -> Result<PathBuf>
    {
        for (name,key) in [("model.step","step_sha256"),("model.brep","brep_sha256")]
        {
            let file = read_limited(&self.stage.path().join(name),FILE_LIMIT)?;
            if Some(sha256(&file).as_str()) != binding[key].as_str()
            {
                return Err(Error::Integrity("별도 CAD reader의 원본 사본이 달라졌습니다."));
            }
        }
        let raw = read_limited(&self.stage.path().join("output/verified.json"),1024 * 1024)?;
        let read: Value = serde_json::from_slice(&raw)?;
        if read["run_id"] != json!(self.run) || read["snapshot"] != self.snapshot
            || read["worker_occt"].as_str().is_none()
        {
            return Err(Error::Integrity("별도 CAD reader 응답의 작업과 스냅샷이 다릅니다."));
        }
        super::step_input::check_report(&self.worker_input,&read["verification"])?;
        validate_report(&read["verification"],binding)?;
        let report = json!({"schema":"rfad.step-verification/0.1","run_id":self.run,"snapshot":self.snapshot,
            "status":"generated_unverified","input":binding,"verification":read["verification"],
            "physics_verified":false,"manufacturing_verified":false});
        let report = canonical_bytes(&report)?;
        let folder = format!("{project_path}/artifacts/{}", self.run);
        crate::archive::validate_path(&folder)?;
        let reference = json!({"artifact_id":Uuid::new_v5(&self.run,b"verification"),"uri":format!("{folder}/verification.json"),
            "sha256":sha256(&report),"bytes":report.len(),"producer":"rfad.step-verification/0.1","role":"verification",
            "media_type":"application/json","run_id":self.run,"snapshot_id":self.snapshot["snapshot_id"],
            "status":"generated_unverified","profile_id":CAD_PROFILE});
        let manifest = json!({"schema":"rfad.step-verification-manifest/0.1","run_id":self.run,"snapshot":self.snapshot,
            "original_job_id":binding["original_job_id"],"source_manifest_sha256":binding["source_manifest_sha256"],
            "status":"generated_unverified","input_sha256":self.input_hash,"artifacts":[reference],
            "runtime":{"engine":"OCCT","version":read["worker_occt"],"worker_sha256":self.worker_hash}});
        let destination = root.join(folder);
        let stage = self.stage.path().join("publish");
        fs::create_dir(&stage)?;
        fs::write(stage.join("verification.json"),report)?;
        fs::write(stage.join("manifest.json"),canonical_bytes(&manifest)?)?;
        fs::create_dir_all(destination.parent().expect("검수 게시 경로에 상위 폴더가 필요합니다."))?;
        fs::rename(stage,&destination)?;
        Ok(destination.join("manifest.json"))
    }
}

pub(crate) fn validate_report(report: &Value, input: &Value) -> Result<()>
{
    const TOLERANCE_MM: f64 = 1e-6;
    if report["status"] != "passed_same_kernel" || report["kernel_independent"] != false
        || report["reader"] != "OCCT STEPCAFControl_Reader" || report["linear_tolerance_mm"] != json!(TOLERANCE_MM)
        || report["environment_sources"] != input["environment_sources"]
    {
        return Err(Error::Integrity("별도 STEP 재수신의 도구 또는 검수 범위가 다릅니다."));
    }
    let bodies = report["bodies"].as_array().ok_or(Error::Integrity("재수신한 몸체 목록을 읽을 수 없습니다."))?;
    let expected: BTreeSet<_> = input["body_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let received: BTreeSet<_> = bodies.iter().filter_map(|body| body["id"].as_str()).collect();
    let environment = placements(&input["environment_placement"]);
    if received != expected || received.len() != bodies.len()
        || bodies.iter().any(|body| !valid_measure(body,TOLERANCE_MM)
            || (!environment.contains_key(body["id"].as_str().unwrap_or("")) && !valid_section(body,TOLERANCE_MM)))
        || !valid_measure(&report["brep"],TOLERANCE_MM)
    {
        return Err(Error::Integrity("재수신한 STEP 또는 B-rep의 몸체와 측정값이 다릅니다."));
    }
    let solids = bodies.iter().try_fold(0u64, |count,body| count.checked_add(body["solid_count"].as_u64()?));
    let contacts = report["via_contacts"].as_array().ok_or(Error::Integrity("재수신한 비아 접촉 목록을 읽을 수 없습니다."))?;
    let actual_pairs: BTreeSet<_> = contacts.iter().filter_map(|item| Some((item["barrel"].as_str()?,item["pad"].as_str()?))).collect();
    let expected_pairs: BTreeSet<_> = input["via_contacts"].as_array().into_iter().flatten()
        .filter_map(|item| Some((item["barrel"].as_str()?,item["pad"].as_str()?))).collect();
    if solids != input["solid_count"].as_u64() || report["brep"]["solid_count"] != input["solid_count"]
        || actual_pairs != expected_pairs || actual_pairs.len() != contacts.len()
        || contacts.iter().any(|contact| contact["distance_mm"].as_f64().is_none_or(|gap| !(0.0..=TOLERANCE_MM).contains(&gap)))
    {
        return Err(Error::Integrity("재수신한 고체 수 또는 비아와 패드의 접촉이 다릅니다."));
    }
    let actual = placements(&report["environment_placement"]);
    if actual.len() != environment.len() || environment.iter().any(|(id,source)| {
        actual.get(id).is_none_or(|target| !valid_placement(source,target,&expected,TOLERANCE_MM))
    })
    {
        return Err(Error::Integrity("재수신한 외부 물체의 실제 간격 또는 근거점이 다릅니다."));
    }
    Ok(())
}

fn placements(value: &Value) -> BTreeMap<&str,&Value>
{
    value.as_array().into_iter().flatten().filter_map(|row| Some((row["id"].as_str()?,row))).collect()
}

fn valid_placement(source: &Value, target: &Value, names: &BTreeSet<&str>, tolerance: f64) -> bool
{
    let (Some(before),Some(after)) = (source["clearance_mm"].as_f64(),target["clearance_mm"].as_f64()) else
    {
        return false;
    };
    let relation = if after <= tolerance {"touching"} else {"separated"};
    let points = target["witness_points_mm"].as_array().filter(|points| points.len() == 2);
    after >= 0.0 && (before-after).abs() <= tolerance && target["relation"] == relation
        && target["nearest_id"].as_str().is_some_and(|id| names.contains(id) && target["id"] != id)
        && target["material_id"] == source["material_id"] && target["electrical_connection"] == "not_evaluated"
        && points.is_some_and(|points| points.iter().all(|point| {
            point.as_array().is_some_and(|coordinates| coordinates.len() == 3
                && coordinates.iter().all(|value| value.as_f64().is_some_and(f64::is_finite)))
        }))
}

fn valid_measure(body: &Value, tolerance: f64) -> bool
{
    let Some(volume) = body["volume_mm3"].as_f64().filter(|value| *value > 0.0) else
    {
        return false;
    };
    body["solid_count"].as_u64().is_some_and(|count| count > 0)
        && body["max_bounds_error_mm"].as_f64().is_some_and(|value| (0.0..=tolerance).contains(&value))
        && body["volume_error_mm3"].as_f64().is_some_and(|value| (0.0..=(volume * 1.0000001e-7).max(tolerance.powi(3))).contains(&value))
}

fn valid_section(body: &Value, tolerance: f64) -> bool
{
    let (Some(loops),Some(holes),Some(area_tolerance)) =
        (body["section_loop_count"].as_u64(),body["through_hole_count"].as_u64(),body["section_area_tolerance_mm2"].as_f64()) else
    {
        return false;
    };
    loops > holes && area_tolerance >= tolerance.powi(2)
        && body["section_area_error_mm2"].as_f64().is_some_and(|value| (0.0..=area_tolerance).contains(&value))
        && ["center_error_mm","thickness_error_mm"].into_iter()
            .all(|field| body[field].as_f64().is_some_and(|value| (0.0..=tolerance).contains(&value)))
}
