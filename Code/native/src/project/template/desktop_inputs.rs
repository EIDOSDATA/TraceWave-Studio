//! @brief 카드 입력과 명시 초기식의 산술만 검사한다. 도체 생성과 적용은 별도 검토를 거친다.

use super::{Draft, Error, Issue, Project, Result, Value, fields, geometry, input, json, lookup, targets};

#[cfg(test)]
mod tests;

/// @brief 입력 검토와 최종 후보에 같은 버전·내용 해시의 내장 카드만 사용한다.
pub(super) fn checked_card(reference: &Value) -> Draft<&'static Value>
{
    fields(reference, &["template_id", "version", "content_hash"], "template")?;
    let card = lookup(&reference["template_id"], &reference["version"])
        .ok_or_else(|| Issue::at("E_UNSUPPORTED", "지원하지 않는 템플릿 또는 버전입니다.", "template"))?;
    if reference["content_hash"] != card["content_hash"]
    {
        return Err(Issue::at("E_CONFLICT", "선택한 템플릿 내용이 변경되었습니다. 다시 조회하십시오.", "template.content_hash"));
    }
    Ok(card)
}

/// @brief 현재 고정 목표와 도체층을 검사하고 공개 합성과 동일한 수량 판독기에서 계산한다.
fn evaluate(document: &Value, data: &Value) -> Draft<Value>
{
    let card = checked_card(&data["template"])?;
    let selected = targets(document, &data["target_refs"])?;
    let mode = data["mode"].as_str().unwrap_or_default();
    let (inputs, estimate) = input::normalize(card, &data["explicit_inputs"], mode, &data["seed"], &selected)?;
    geometry::validate_binding(document, &data["binding"], card)?;
    Ok(json!({"inputs":inputs,"initial_estimate":estimate,"issues":[]}))
}

impl Project
{
    /// @brief 편집 화면에서 원본과 입력값을 대조할 때만 사용한다. 형상이나 적용 해시는 생성하지 않는다.
    pub fn check_desktop_template_inputs(&self, data: &Value) -> Result<Value>
    {
        let revision = self.head();
        if data["expected_revision"] != json!(revision)
        {
            return Err(Error::Conflict("문헌 입력의 기준 개정이 변경되었습니다. 프로젝트를 다시 조회하십시오."));
        }
        let document = self.read_revision(revision)?;
        let mut response = match evaluate(&document, data)
        {
            Ok(inputs) => inputs,
            Err(issue) => json!({"issues":[{"code":issue.code,"message":issue.message,"details":issue.details}]}),
        };
        response["revision_id"] = json!(revision);
        response["can_apply"] = json!(false);
        Ok(response)
    }
}
