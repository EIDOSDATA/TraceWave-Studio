//! @brief RF 캠페인 생성·취소·판정의 원래 응답을 등록 정의와 대응시킨다.

use super::*;

/// @brief 생성 응답은 계획과 기준 설계를 묶어서 한 번만 보존한다.
fn creation(entry: &Value, plan: &Value, response: &Value) -> Result<Value>
{
    let snapshot = &entry["snapshot"];
    let expected = json!({
        "validation_id":entry["id"], "state":"plan", "plan_hash":entry["definition"]["sha256"], "snapshot":snapshot,
    });
    if response != &expected
    {
        return Err(Error::Integrity("캠페인 생성 당시의 RF 계획과 설계 등록이 다릅니다."));
    }
    Ok(json!({"expected_revision":snapshot["revision_id"], "name":entry["name"], "review_hash":plan["review_hash"]}))
}

/// @brief 판정은 요청마다 별도 보고서를 발행하므로 같은 입력의 여러 응답을 보고서 ID로 구분한다.
fn assessment(reports: &[Value], response: &Value, seen: &mut BTreeSet<Uuid>) -> Result<()>
{
    let id = original::identity(&response["report_id"])?;
    let mut item = response.clone();
    if let Some(object) = item.as_object_mut()
    {
        object.remove("validation_id");
    }
    if !seen.insert(id) || !reports.contains(&item)
    {
        return Err(Error::Integrity("RF 판정 영수증과 보고서가 일대일로 대응하지 않습니다."));
    }
    Ok(())
}

/// @brief ID로는 생성 응답을, 키로는 선택한 당시의 응답을 조회한다. 단계 실행은 별도 작업으로 남긴다.
pub(super) fn verify(state: &State, key: Option<Uuid>, entry: &Value, plan: &Value, active: bool)
    -> Result<(&'static str, Value, usize)>
{
    let reports = entry["reports"].as_array().ok_or(Error::Integrity("RF 판정 기록을 확인할 수 없습니다."))?;
    let mut seen = BTreeSet::new();
    let mut count = 0;
    let mut created = false;
    let mut cancelled = false;
    let mut selected = None;
    for (index, receipt) in &state.rf_validation_receipts
    {
        let response = &receipt.response;
        if response["validation_id"] != entry["id"]
        {
            continue;
        }
        if overlaps(state, index) || state.jobs.contains_key(index)
        {
            return Err(Error::Integrity("다른 접수와 RF 캠페인의 요청 키가 중복됐습니다."));
        }
        let target = json!({"validation_id":entry["id"]});
        let (action, input) = if response.get("snapshot").is_some()
        {
            if created
            {
                return Err(Error::Integrity("RF 캠페인 생성 영수증이 여러 건입니다."));
            }
            created = true;
            ("create", creation(entry, plan, response)?)
        }
        else if response.get("report_id").is_some()
        {
            assessment(reports, response, &mut seen)?;
            ("assess", target)
        }
        else
        {
            let status = &response["status"];
            if !matches!(status.as_str(), Some("cancel_requested" | "cancelled"))
                || response != &json!({"validation_id":entry["id"], "status":status})
                || (active && status == "cancelled") || (entry["started_at"].is_null() && status == "cancel_requested")
            {
                return Err(Error::Integrity("RF 검증 취소 응답과 실행 상태가 다릅니다."));
            }
            cancelled = true;
            ("cancel", target)
        };
        if receipt.digest != digest(state.project_id, action, &input)?
        {
            return Err(Error::Integrity("RF 검증 요청 해시가 등록한 입력과 다릅니다."));
        }
        count += 1;
        if key == Some(*index) || (key.is_none() && action == "create")
        {
            selected = Some((action, response.clone()));
        }
    }
    if !created || entry["cancelled"] != cancelled || seen.len() != reports.len()
    {
        return Err(Error::Integrity("RF 캠페인의 생성·취소·판정 응답과 마지막 등록 기록이 다릅니다."));
    }
    let (action, response) = selected.ok_or(Error::Integrity("선택한 RF 접수 기록이 없습니다."))?;
    Ok((action, response, count))
}
