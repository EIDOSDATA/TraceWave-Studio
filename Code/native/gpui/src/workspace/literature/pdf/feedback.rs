//! @brief 문헌 카드의 대조 결과와 사용자가 다시 선택할 원문을 한 곳에 표시한다.

use super::LiteratureView;
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use tracewave_core::Error;

pub(super) struct Feedback
{
    pub(super) text: String,
    pub(super) diagnostic: Option<String>,
}

impl Feedback
{
    /// @brief 현재 개정에서 같은 카드를 다시 조회하도록 안내한다.
    pub(super) fn revision_changed() -> Self
    {
        Self
        {
            text: "설계 개정이 바뀌었습니다. 문헌 카드를 다시 여세요.".into(),
            diagnostic: Some("파일 선택을 시작한 개정과 현재 개정이 다릅니다.".into()),
        }
    }

    /// @brief 시스템에 전달한 열기 요청과 외부 뷰어의 실제 표시를 구분한다.
    pub(super) fn requested(name: &str) -> Self
    {
        Self
        {
            text: format!("{name} 원문 해시가 일치해 기본 앱에 PDF 열기를 요청했습니다."),
            diagnostic: None,
        }
    }

    /// @brief 취소한 파일 선택은 카드나 치수 초안을 변경하지 않는다.
    pub(super) fn cancelled(name: &str) -> Self
    {
        Self
        {
            text: format!("{name} 원문 선택을 취소했습니다."),
            diagnostic: None,
        }
    }

    /// @brief 파일 선택 창을 열지 못한 경우 검증 실패와 구분한다.
    pub(super) fn unavailable(name: &str, reason: String) -> Self
    {
        Self
        {
            text: format!("{name}의 파일 선택 창을 열지 못했습니다. 다시 시도하세요."),
            diagnostic: Some(reason),
        }
    }

    /// @brief 사용자 조치와 내부 진단을 분리하고 잘못된 파일을 열지 않는다.
    pub(super) fn wrong_file(name: &str, source: &str, error: Error) -> Self
    {
        let reason = match &error
        {
            Error::Integrity(_) => "선택한 PDF가 원문과 다릅니다.",
            Error::Schema(_) => "PDF 형식의 파일이 필요합니다.",
            Error::Resource(_) => "파일 크기가 32 MiB를 넘습니다.",
            Error::Conflict(_) => return Self::revision_changed(),
            _ => "파일을 읽지 못했습니다. 위치와 읽기 권한을 확인하세요.",
        };
        Self
        {
            text: format!("{reason} {name}의 {source} 원문 PDF를 다시 선택하세요."),
            diagnostic: Some(error.to_string()),
        }
    }
}

impl LiteratureView
{
    /// @brief 카드 적용 안내를 보존하고 파일 대조 중과 오류 시에만 별도 안내를 우선한다.
    pub(in crate::workspace::literature) fn card_notice(&self) -> Stateful<Div>
    {
        let result = self.pdf.feedback.as_ref();
        let diagnostic = result.and_then(|item| item.diagnostic.as_ref());
        let text = if self.pdf.pending
        {
            "선택한 카드와 대조할 원문 PDF를 고르세요.".to_owned()
        }
        else if let Some(item) = result
        {
            item.text.clone()
        }
        else
        {
            self.notice.clone().unwrap_or_else(|| "카드 선택과 입력만으로 설계가 변경되지 않습니다.".to_owned())
        };
        let line = div().id("literature-notice").accessibility_id("literature-notice")
            .flex_none().text_sm().aria_label(text.clone()).child(text);
        if let Some(detail) = diagnostic
        {
            crate::tool_icons::hint(line.role(Role::Alert).px_2().py_1()
                .bg(rgb(0xfff6e8)).text_color(rgb(0x85400d)), "원문 PDF 확인", detail, None)
        }
        else
        {
            line.role(Role::Status).text_color(rgb(0x425970))
        }
    }
}
