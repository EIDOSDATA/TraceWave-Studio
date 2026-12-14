//! @brief 검토 결과에서는 확인할 내용과 조치부터 읽고 원문과 대조할 해시를 뒤에 둔다.

use super::{LiteratureView, label, rows, section_title, string};
use super::super::{captions, inputs};
use gpui::{Div, Role, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 사용자 문구의 첫 진단 코드만 분리하고 대상 이름과 해결 방법을 유지한다.
fn issue_label(message: &str, code: &str) -> String
{
    if code.is_empty()
    {
        return message.to_owned();
    }
    message.replacen(&format!("{code} · "), "", 1)
}

impl LiteratureView
{
    /// @brief 화면에 보이는 설명과 접근성 이름, 도구 설명의 전체 진단은 같은 기록을 따른다.
    pub(super) fn evidence(&self, review: &Value) -> Div
    {
        let card = self.card();
        div().flex().flex_col().gap_1().child(section_title("고정 개정의 검토 결과"))
            .when_some(review["generation"]["summary"].as_str(), |panel, summary|
            {
                panel.child(label("literature-generation", captions::generation(card, summary)))
            })
            .children(rows(&review["issues"]).iter().enumerate().map(|(index, issue)|
            {
                let message = inputs::issue_text(card, issue);
                let text = issue_label(&message, string(&issue["code"]));
                let id = format!("literature-issue-{index}");
                let row = div().id(id.clone()).accessibility_id(id).role(Role::Alert)
                    .aria_label(message.clone()).text_color(rgb(0x85400d)).child(text);
                crate::tool_icons::hint(row, "검토 진단", &message, None)
            }))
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
