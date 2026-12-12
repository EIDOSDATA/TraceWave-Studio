//! @brief 해석에 포함한 재료의 실제 수량과 출처를 봉인한 원본에서 읽는다.

use super::{BTreeSet, Result, Value, json};

#[cfg(test)]
mod tests;

/// @brief 격자 계산이 성공한 경우에만 실행 환경과 사용한 물성 및 급전별 시간 상한을 보인다.
pub(super) fn desktop_review(plan: &Value) -> Result<Value>
{
    let mut report = crate::solver::preview_pcb(plan, true)?;
    add_scope(&mut report, plan);
    Ok(report)
}

/// @brief 유전체 층과 도전 시트의 참조를 구분하고 제외한 물체와 미사용 재료는 표시하지 않는다.
fn add_scope(report: &mut Value, plan: &Value)
{
    let document = &plan["source_semantics"];
    let mut sheets = BTreeSet::new();
    let mut layers = BTreeSet::new();
    for source in plan["case"]["projection"]["property_sources"].as_array().into_iter().flatten()
    {
        if let Some(id) = source["conducting_sheet"]["material_id"].as_str()
        {
            sheets.insert(id);
        }
        else if let Some(id) = source["material_id"].as_str()
        {
            layers.insert(id);
        }
    }
    let mut materials = Vec::new();
    for material in document["materials"].as_array().into_iter().flatten()
    {
        let Some(id) = material["id"].as_str() else
        {
            continue;
        };
        let sheet = sheets.contains(id);
        let layer = layers.contains(id);
        if sheet || layer
        {
            materials.push(material_row(document, material, sheet, layer));
        }
    }
    report["desktop_scope"] = json!({
        "runtime":plan["runtime_identity"],"model_report":plan["model_report"],"materials":materials
    });
    report["execution_estimate"]["excitation_wall_limit_seconds"] = json!(crate::solver::PCB_EXCITATION_LIMIT_SECONDS);
}

/// @brief 수량을 참조한 물성도 실제 SI 값과 원래 매개변수 ID를 보존하며 계산에 쓴 출처만 더한다.
fn material_row(document: &Value, material: &Value, sheet: bool, layer: bool) -> Value
{
    let mut row = json!({"id":material["id"],"name":material["name"]});
    let mut refs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut collect = |record: &Value|
    {
        for source in record["source_refs"].as_array().into_iter().flatten().filter_map(Value::as_str)
        {
            if seen.insert(source.to_owned())
            {
                refs.push(source.to_owned());
            }
        }
    };
    collect(material);
    let conductivity = sheet || (layer && material["model"] == "isotropic_constant");
    for (field, consumed) in [("epsilon_r", layer), ("tan_delta", layer), ("conductivity", conductivity)]
    {
        let raw = &material[field];
        let mut value = raw.clone();
        if let Some(id) = raw["parameter_id"].as_str()
        {
            let quantity = &document["parameters"][id]["quantity"];
            if quantity.is_object()
            {
                value = quantity.clone();
                value["parameter_id"] = json!(id);
            }
        }
        if consumed
        {
            collect(&value);
        }
        row[field] = value;
    }
    row["source_refs"] = json!(refs);
    row
}
