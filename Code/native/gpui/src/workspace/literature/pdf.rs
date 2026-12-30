//! @brief 출처 상세에 표시한 문헌과 사용자가 고른 PDF를 같은 카드와 개정에서만 대조한다.

mod feedback;

#[cfg(test)]
mod tests;

use super::{LiteratureView, Workspace, control, string};
use feedback::Feedback;
use gpui::{App, Context, Div, PathPromptOptions, Stateful, Window, prelude::*};
use uuid::Uuid;

/// @brief 파일 창을 띄운 단추와 그 응답이 같은 조회에 속하는지 확인한다.
pub(super) struct Picker
{
    ticket: Uuid,
    pending: bool,
    query: String,
    feedback: Option<Feedback>,
}

impl Picker
{
    /// @brief 닫은 뒤 같은 카드로 다시 열어도 이전 창의 응답을 받지 않는다.
    pub(super) fn new() -> Self
    {
        Self
        {
            ticket: Uuid::new_v4(),
            pending: false,
            query: String::new(),
            feedback: None,
        }
    }

    /// @brief 초점 이동이나 다시 그리기는 현재 대조 상태를 바꾸지 않는다.
    pub(super) fn search_changed(&mut self, query: &str)
    {
        if query != self.query
        {
            self.reset();
            self.query = query.to_owned();
        }
    }

    /// @brief 검색이나 카드가 바뀌거나 상세를 떠나면 그때의 안내와 요청을 함께 끝낸다.
    pub(super) fn reset(&mut self)
    {
        self.ticket = Uuid::new_v4();
        self.pending = false;
        self.feedback = None;
    }

    /// @brief 카드와 검색이 같은 동안만 출처·치수 전환과 파일 선택 명령을 공유한다.
    pub(super) fn ticket(&self) -> Uuid
    {
        self.ticket
    }

    /// @brief 같은 명령에서 동시에 두 파일 창이 열리지 않게 한다.
    fn start(&mut self, ticket: Uuid) -> bool
    {
        if self.pending || self.ticket != ticket
        {
            return false;
        }
        self.pending = true;
        self.feedback = None;
        true
    }

    /// @brief 이전 파일 창의 응답이 새 요청을 해제하지 못하게 한다.
    fn finish(&mut self, ticket: Uuid) -> bool
    {
        if !self.pending || self.ticket != ticket
        {
            return false;
        }
        self.reset();
        true
    }
}

impl LiteratureView
{
    /// @brief 닫기 확인이나 입력 단계에서 이전 카드의 대조 단추를 사용할 수 없다.
    fn pdf_visible(&self, cx: &App) -> bool
    {
        self.details && !self.editing && self.closing.is_none() && self.refresh_error.is_none()
            && self.preview.is_none() && self.visible_selection(cx)
            && self.search.read(cx).committed_value() == Some(self.pdf.query.as_str())
            && self.card()["evidence"]["sha256"].is_string()
    }

    /// @brief 원문 대조 중에도 명령의 위치를 유지하고 같은 초점으로 재시도한다.
    pub(super) fn pdf_button(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let title = "원문 PDF 확인 후 열기";
        let ticket = self.pdf.ticket;
        let button = control("literature-pdf", title, 49).track_focus(&self.pdf_focus);
        let button = crate::tool_icons::hint(button, title,
            "선택한 파일과 이 카드의 원문 해시가 일치하면 기본 PDF 앱에 열기를 요청합니다.", None);
        if self.pdf.pending
        {
            return button.tab_stop(false).cursor_default();
        }
        button.on_click(cx.listener(move |workspace, _, window, cx|
        {
            workspace.open_card_pdf(ticket, window, cx);
        }))
    }
}

impl Workspace
{
    /// @brief 선택을 시작한 개정과 카드가 그대로일 때만 파일을 검증하고 외부 앱에 전달한다.
    fn open_card_pdf(&mut self, ticket: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else
        {
            return;
        };
        if !view.pdf_visible(cx) || !view.pdf.start(ticket)
        {
            return;
        }
        let id = string(&view.card()["template_id"]).to_owned();
        let revision = self.project.head();
        if view.context["expected_revision"] != serde_json::json!(revision)
        {
            view.pdf.reset();
            view.pdf.feedback = Some(Feedback::revision_changed());
            cx.notify();
            return;
        }
        let chooser = cx.prompt_for_paths(PathPromptOptions
        {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("카드와 대조할 PDF 선택".into()),
        });
        cx.spawn_in(window, async move |entity, cx|
        {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    let Some(view) = &mut workspace.literature else
                    {
                        return;
                    };
                    if !view.pdf.finish(ticket)
                    {
                        return;
                    }
                    cx.notify();
                    if !view.pdf_visible(cx) || view.card()["template_id"] != id
                    {
                        return;
                    }
                    if workspace.project.head() != revision || view.context["expected_revision"] != serde_json::json!(revision)
                    {
                        view.pdf.feedback = Some(Feedback::revision_changed());
                        return;
                    }
                    let card = view.card();
                    let name = string(&card["evidence"]["geometry_id"]);
                    let source = string(&card["source"]["source_id"]);
                    let feedback = match chosen
                    {
                        Ok(Some(path)) => match workspace.project.verify_desktop_template_source_pdf(revision, &id, &path)
                        {
                            Ok(verified) =>
                            {
                                cx.open_with_system(&verified);
                                Feedback::requested(name)
                            }
                            Err(error) => Feedback::wrong_file(name, source, error),
                        },
                        Ok(None) => Feedback::cancelled(name),
                        Err(error) => Feedback::unavailable(name, error),
                    };
                    view.pdf.feedback = Some(feedback);
                    view.pdf_focus.focus(window, cx);
                    window.on_next_frame(|window, _| window.refresh());
                });
            });
        }).detach();
        cx.notify();
    }
}
