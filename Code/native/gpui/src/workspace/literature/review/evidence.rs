//! @brief 검토 결과에서는 확인할 내용과 조치부터 읽고 원문과 대조할 해시를 뒤에 둔다.

use super::{LiteratureView, label, rows, section_title, string};
use super::super::{captions, inputs::{issue_label, issue_text}};
use gpui::{Div, Role, div, prelude::*, rgb};
use serde_json::Value;

impl LiteratureView
{
    /// @brief 적용 차단 사유는 입력 수정 안내 옆에, 적용 가능한 후보의 경고는 검토 근거에 표시한다.
    pub(super) fn review_issues(&self, review: &Value) -> Div
    {
        let card = self.card();
        div().flex().flex_col().gap_1()
            .children(rows(&review["issues"]).iter().enumerate().map(|(index, issue)|
            {
                let message = issue_text(card, issue, !rows(&self.context["bindings"]).is_empty());
                let text = issue_label(&message, string(&issue["code"]));
                let id = format!("literature-issue-{index}");
                let row = div().id(id.clone()).accessibility_id(id).role(Role::Alert)
                    .aria_label(message.clone()).text_color(rgb(0x85400d)).child(text);
                crate::tool_icons::hint(row, "검토 진단", &message, None)
            }))
    }

    /// @brief 후보의 생성 근거와 검토한 사본의 해시를 구분한다.
    pub(super) fn evidence(&self, review: &Value, allowed: bool) -> Div
    {
        let card = self.card();
        div().flex().flex_col().gap_1().child(section_title("고정 개정의 검토 결과"))
            .when_some(review["generation"]["summary"].as_str(), |panel, summary|
            {
                panel.child(label("literature-generation", captions::generation(card, summary)))
            })
            .when(allowed && !rows(&review["issues"]).is_empty(), |panel| panel.child(self.review_issues(review)))
            .child(label("literature-review-card", format!("카드 SHA-256 {}", string(&card["content_hash"]))))
            .when_some(review["preview_hash"].as_str(), |panel, hash|
            {
                panel.child(label("literature-hash", format!("검토 SHA-256 {hash}")))
            })
    }
}

#[cfg(test)]
mod tests
{
    use super::issue_label;

    /// @brief 표시용 진단에서 항목 이름과 본문 중간의 같은 문자열을 보존한다.
    #[test]
    fn only_the_code_mark_is_hidden()
    {
        assert_eq!(issue_label("도체층 · E_LAYER · 다시 선택하세요.", "E_LAYER"), "도체층 · 다시 선택하세요.");
        assert_eq!(issue_label("E_PORT · E_PORT · 사용자 값", "E_PORT"), "E_PORT · 사용자 값");
        assert_eq!(issue_label("원래 값 · 변경 값", ""), "원래 값 · 변경 값");
    }
}
