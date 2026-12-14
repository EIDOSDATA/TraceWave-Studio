//! @brief 원본 기록을 편집하거나 가져올 때 검토 전후의 상태와 고정 출처를 오른쪽에 유지한다.

use super::{CLASSIFICATIONS, Draft, Value, section_title, status};
use gpui::{Div, div, prelude::*, rgb};

/// @brief 검토한 후보와 실제 적용을 구분하며 빈 후보의 적용 가능성을 추정하지 않는다.
fn phase(candidate: Option<&Value>) -> &'static str
{
    match candidate
    {
        None => "입력 중 · 검토 전",
        Some(value) if value["can_apply"] == true => "검토 완료 · 적용 전",
        Some(_) => "검토 오류 · 수정 필요",
    }
}

impl Draft
{
    /// @brief 현재 선택한 다른 원본과 무관하게 편집을 시작한 자료의 개정과 해시만 표시한다.
    pub(in crate::result_view::measurement) fn properties(&self) -> Div
    {
        let candidate = self.review.as_ref().map(|review| &review.candidate);
        let classification = CLASSIFICATIONS.iter()
            .find(|(_, _, key)| *key == self.classification)
            .map_or("분류 미정", |(_, label, _)| *label);
        let message = if self.needs_recheck()
        {
            "재검토 필요 · 적용 보류"
        }
        else
        {
            phase(candidate)
        };
        let mut panel = div().min_w_0().flex().flex_col().p_2().gap_2()
            .child(section_title("시료와 교정"))
            .child(status("measurement-draft-phase", message.to_owned())
                .p_2().bg(rgb(0xe7f1ff)).text_color(rgb(0x174982))
                .when(self.needs_recheck(), |label| label.bg(rgb(0xfff6e6)).text_color(rgb(0x804000))))
            .child(status("measurement-draft-class", classification.to_owned()))
            .child(status("measurement-draft-base", format!("편집 기준 개정 {}", self.revision)));
        if let Some(import) = &self.import
        {
            let (description, digest) = import.description();
            panel = panel.child(section_title("가져올 원문"))
                .child(status("measurement-draft-file", description))
                .child(status("measurement-draft-proof", format!("원문 SHA-256 {digest}")));
        }
        else
        {
            let origin = self.source["source_revision"]["id"].as_str().unwrap_or("미정");
            panel = panel.child(section_title("기록 대상"))
                .child(status("measurement-draft-origin", format!("자료 개정 {origin}")));
            if let Some(hash) = self.previous_record["sha256"].as_str()
            {
                panel = panel.child(status("measurement-draft-proof", format!("이전 기록 SHA-256 {hash}")));
            }
        }
        panel.child(status("measurement-draft-scope",
            "자료와 교정 조건을 기록합니다. 실측 일치 여부는 별도로 검증하십시오.".to_owned())
            .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)))
    }
}

#[cfg(test)]
mod tests
{
    use super::phase;
    use serde_json::json;

    /// @brief 검토 결과가 명시적으로 허용할 때만 적용 전 상태를 표시한다.
    #[test]
    fn draft_phase_requires_an_explicit_review()
    {
        assert_eq!(phase(None), "입력 중 · 검토 전");
        assert_eq!(phase(Some(&json!({}))), "검토 오류 · 수정 필요");
        assert_eq!(phase(Some(&json!({"can_apply": false}))), "검토 오류 · 수정 필요");
        assert_eq!(phase(Some(&json!({"can_apply": true}))), "검토 완료 · 적용 전");
    }
}
