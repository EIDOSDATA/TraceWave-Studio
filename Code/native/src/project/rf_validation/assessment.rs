//! @brief 실제 PEC 산출물을 독립 기준식으로 다시 확인하고 별도의 불변 판정을 게시한다.

use super::*;
use crate::rf_reference::assess_dipole;

struct Evidence
{
    source: Value,
    pin: Value,
    normalized_ref: Value,
    radiation_ref: Value,
    normalized: Value,
    radiation: Value,
}

impl Project
{
    /// @brief 실행 원본을 바꾸지 않고 현재 캠페인의 명시 비교 기록을 추가한다.
    pub(super) fn assess_rf_campaign(&self, record: &mut Campaign, now: i64) -> Result<Value>
    {
        if record.reports.len() >= MAX_REPORTS
        {
            return Err(Error::Resource("한 캠페인의 판정 보고서 상한 16개에 도달했습니다."));
        }
        let plan = verified_json(self, &record.definition)?;
        if plan["assessment_engine"] != definition::assessment_engine()?
        {
            return Err(Error::Version("검토 시 고정한 판정 구현이 변경되었습니다. 새 캠페인 검토가 필요합니다."));
        }
        if record.lifecycle(self)?.1
        {
            return Err(Error::Conflict("실행 중이거나 종료가 미확인인 작업은 판정할 수 없습니다."));
        }
        let mut view = record.current_view(self, now)?;
        let status = view["validation_states"].as_object_mut().ok_or(Error::Integrity("검증 상태 목록이 필요합니다."))?;
        for (axis, state) in status
        {
            state["reason"] = json!(if matches!(axis.as_str(), "manufacturing" | "measurement")
            {
                "제작 또는 측정 조건을 입력 자료로 확정하지 않았습니다."
            }
            else
            {
                "이 판정에서 해당 검증 축을 평가하지 않았습니다."
            });
        }
        let mut rows = Vec::new();
        let mut observations = Vec::new();
        let mut terminations = Vec::new();
        let mut passed = true;
        let cases = view["cases"].as_array_mut().ok_or(Error::Integrity("검증 사례 목록이 필요합니다."))?;
        for case in cases
        {
            if !case["blocked_reason"].is_null()
            {
                rows.push(row(case, "실행 전 조건", "blocked_before_execution", &case["blocked_reason"], json!({})));
                continue;
            }
            if case["phase_states"]["solve"]["state"] != "completed"
            {
                rows.push(row(case, "독립 참조 비교", "not_evaluated", &json!("성공한 계산 원본이 없어 비교하지 않았습니다."), json!({})));
                continue;
            }
            let solved = self.rf_evidence(record, &plan, case, "solve")?;
            let sample = &solved.radiation["frequencies"][0];
            let comparison = assess_dipole(&solved.radiation["recording"]["theta_deg"],
                &sample["normalized_power"], &sample["metrics"])?;
            passed &= comparison["passed"] == true;
            observations.push((case.clone(), sample["metrics"].clone()));
            terminations.push(solved.normalized["termination"].clone());
            comparison_rows(case, &comparison, &sample["metrics"], &mut rows);
            case["source"] = solved.source.clone();
            case["pin"] = solved.pin.clone();
            case["evidence"] = json!({"normalized": solved.normalized_ref, "radiation": solved.radiation_ref});
            case["independent_comparison"] = comparison;
            if case["phase_states"]["postprocess"]["state"] == "completed"
            {
                let derived = self.rf_evidence(record, &plan, case, "postprocess")?;
                let equal = derived.normalized["samples"] == solved.normalized["samples"] && derived.radiation == solved.radiation;
                rows.push(row(case, "같은 원시 결과 재후처리", if equal { "identical" } else { "requires_review" },
                    &json!("등록된 동일 PreparedPlan의 원시 결과만 재사용했습니다."),
                    json!({"actual": u8::from(equal), "expected": 1, "unit": "boolean"})));
                case["postprocess_evidence"] = json!({"source": derived.source, "pin": derived.pin,
                    "normalized": derived.normalized_ref, "radiation": derived.radiation_ref});
            }
            else
            {
                rows.push(row(case, "같은 원시 결과 재후처리", "not_evaluated",
                    &json!("성공한 별도 재후처리 기록이 없습니다."), json!({})));
            }
        }
        if observations.len() == 3
        {
            observations.sort_by_key(|(case, _)| case["level"].as_u64());
            for adjacent in observations.windows(2)
            {
                let (previous_case, prior) = &adjacent[0];
                let (current_case, actual) = &adjacent[1];
                let previous_name = previous_case["name"].as_str().ok_or(Error::Integrity("이전 PEC 사례 이름이 필요합니다."))?;
                for (metric, label) in [("directivity_linear", "지향성"), ("radiation_efficiency", "방사 효율")]
                {
                    let prev = prior[metric].as_f64().ok_or(Error::Integrity("이전 PEC 방사량의 수치가 필요합니다."))?;
                    let next = actual[metric].as_f64().ok_or(Error::Integrity("현재 PEC 방사량의 수치가 필요합니다."))?;
                    let relative = (prev != 0.0).then(|| (next - prev).abs() / prev.abs());
                    rows.push(row(current_case, &format!("{label} 인접 격자 상대 변화"), "observed",
                        &json!(format!("{previous_name}와 비교. 격자 합격 임계값은 미정입니다.")),
                        json!({"expected": prev, "actual": next, "error": relative})));
                }
            }
            view["validation_states"]["mesh"] = json!({"state": "observed_not_established",
                "reason": "동일 물리 조건의 세 격자를 비교했습니다. 경계/종료조건 축과 수렴 합격은 미확립입니다."});
        }
        if !observations.is_empty()
        {
            view["validation_states"]["independent_reference"] = json!({
                "state": if observations.len() == 3 && passed { "within_preliminary_reference" } else { "requires_review" },
                "reason": "이상 반파장 초도 모델과 실제 유한 반경 PEC 사례의 비교만 수행했습니다."});
            view["validation_states"]["termination"] = json!({"state": "recorded",
                "reason": "계산별 에너지 종료 기록입니다. 독립 시간 수렴 검증과 구분합니다.", "records": terminations});
        }
        view["rows"] = json!(rows);
        view["status"] = json!("partial_evidence");
        view["created_at"] = json!(now);
        view["physics_validated"] = json!(false);
        let id = Uuid::new_v4();
        view["report_id"] = json!(id);
        let view = bounded(view)?;
        let assessment_hash = canonical_hash(&view)?;
        let bytes = canonical_bytes(&view)?;
        if bytes.len() > 128 * 1024 || record.usage.disk_bytes + bytes.len() as u64 > definition::LIMIT.disk_bytes
        {
            return Err(Error::Resource("불변 판정 보고서의 크기 또는 캠페인 디스크 예산을 초과했습니다."));
        }
        let folder = format!("{}/rf-validations/{}/reports", self.api_path()?, record.id);
        self.owned_subfolder(&folder)?;
        let artifact = self.seal_solver_file(&folder, &format!("{id}.json"), &bytes)?;
        let mut report = json!({"report_id": id, "created_at": now, "status": "partial_evidence",
            "assessment_hash": assessment_hash, "artifact": artifact});
        record.reports.push(report.clone());
        record.usage.disk_bytes += bytes.len() as u64;
        report["validation_id"] = json!(record.id);
        Ok(report)
    }

    /// @brief 해당 캠페인의 단계가 소유한 스냅샷·고정 사례·실행기만 판정에 사용한다.
    fn rf_evidence(&self, record: &Campaign, plan: &Value, case: &Value, phase: &str) -> Result<Evidence>
    {
        let operation = &case["phase_states"][phase]["operation_result"];
        let id = identity(&operation["artifact_id"])?;
        let source = json!({"kind": "solver", "artifact_id": id});
        let pin = self.describe_result(&source)?["pin"].clone();
        let normalized_ref = operation["normalized_result"].clone();
        let radiation_ref = operation["radiation_result"].clone();
        let normalized: Value = serde_json::from_slice(&self.read_solver_output(id, &normalized_ref)?)?;
        let radiation = serde_json::from_slice(&self.read_solver_output(id, &radiation_ref)?)?;
        let expected = plan["cases"].as_array().and_then(|cases| cases.iter().find(|row| row["case_id"] == case["case_id"]))
            .ok_or(Error::Integrity("검증 보고서에 해당 고정 사례가 필요합니다."))?;
        let provenance = &normalized["provenance"];
        let case_bytes = canonical_bytes(&expected["fixture"])?;
        let raw_id = &case["phase_states"]["solve"]["operation_result"]["artifact_id"];
        if operation["snapshot"] != record.snapshot || provenance["case_sha256"] != sha256(&case_bytes)
            || (phase == "postprocess" && provenance["raw_result_id"] != *raw_id)
            || provenance["engine_sha256"] != plan["runtime_identity"]["engine_sha256"]
            || provenance["nf2ff_sha256"] != plan["runtime_identity"]["nf2ff_sha256"]
            || !pin.is_object()
        {
            return Err(Error::Integrity("계산의 물리 조건, 원본 또는 런타임이 고정 검증 사례와 다릅니다."));
        }
        Ok(Evidence {source, pin, normalized_ref, radiation_ref, normalized, radiation})
    }
}

/// @brief 각 실제 비교에 그 기준 한계와 별도 전방위 관찰값을 붙인다.
fn comparison_rows(case: &Value, comparison: &Value, metrics: &Value, rows: &mut Vec<Value>)
{
    for (key, label, expected, actual) in [
        ("maximum_pattern_error", "phi=0 정규화 전력 패턴 최대 오차", json!(0.0), comparison["maximum_pattern_error"].clone()),
        ("relative_directivity_error", "이상 반파장 지향성 비교", comparison["reference_directivity"].clone(), metrics["directivity_linear"].clone()),
        ("efficiency_error", "PEC 방사 효율 비교", json!(1.0), metrics["radiation_efficiency"].clone())
    ]
    {
        let tolerance = &comparison["acceptance"][key];
        let error = &comparison[key];
        let state = if error.as_f64().zip(tolerance.as_f64()).is_some_and(|(error, tolerance)| error <= tolerance)
        {
            "within_preliminary_reference"
        }
        else
        {
            "requires_review"
        };
        rows.push(row(case, label, state, &json!("기존 초도 이상 모델 비교 기준입니다. 유한 반경 형상의 정확해나 실측 검증이 아닙니다."),
            json!({"expected": expected, "actual": actual, "error": error, "tolerance": tolerance,
                "criterion_source_refs": [comparison["reference_source"]]})));
    }
    rows.push(row(case, "전체 phi 패턴 최대 오차", "observed",
        &json!("전체 방위각 관찰값입니다. 새 합격 기준을 사후 적용하지 않습니다."),
        json!({"expected": 0.0, "actual": comparison["maximum_pattern_error_all_phi"]})));
}

/// @brief 미정 수치의 null과 실제 판정의 조건·단위를 한 행에 보존한다.
fn row(case: &Value, label: &str, state: &str, reason: &Value, fields: Value) -> Value
{
    let frequency = (case["group"] == "dipole").then_some(2.4e9);
    let mut row = json!({"case_id": case["case_id"], "case_name": case["name"], "label": label, "frequency_hz": frequency,
        "expected": null, "actual": null, "error": null, "tolerance": null, "unit": "ratio", "state": state,
        "reason": reason, "criterion_source_refs": []});
    if let Some(fields) = fields.as_object()
    {
        for (name, value) in fields
        {
            row[name] = value.clone();
        }
    }
    row
}
