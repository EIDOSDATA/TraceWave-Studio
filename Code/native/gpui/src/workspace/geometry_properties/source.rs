//! @brief 선택 도체의 봉인 출처와 현재 값의 비교를 읽기 전용으로 표시한다.

use gpui::{ClipboardItem, Context, Div, KeyDownEvent, PathPromptOptions, Role, Window,
    div, prelude::*, px, rgb};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tracewave_core::Project;
use uuid::Uuid;

use super::{Workspace, control, label, section_title};
use crate::workspace::focus_reveal::FocusTarget;

mod access;
mod assumptions;
mod documents;
mod edits;
mod files;
mod history;
mod layout;
mod quantity;
mod reader;

use access::Frame;
use quantity::quantity;

impl super::GeometryProperties
{
    /// @brief 출처를 보는 동안 다섯 열을 좁은 속성 패널에 넣지 않고 전체 작업 영역을 쓴다.
    pub(in crate::workspace) fn showing_source(&self) -> bool
    {
        self.source.is_some()
    }

    /// @brief 이탈 검토 뒤 같은 도체로 돌아와도 검토 전의 속성·출처 명령은 받지 않는다.
    pub(in crate::workspace) fn renew_property_review(&mut self)
    {
        self.renew_editor_controls();
        if let Some(view) = &mut self.source
        {
            view.frame = Frame::new();
            view.history.reopen();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page
{
    Values,
    Assumptions,
    History,
}

pub(super) struct SourceView
{
    report: Value,
    edits: Option<edits::Edits>,
    revision: Uuid,
    page: Page,
    frame: Frame,
    values: FocusTarget,
    assumptions: assumptions::View,
    history: history::View,
    focus: FocusTarget,
    pdf_focus: FocusTarget,
    reader: reader::Reader,
    picking: Option<Uuid>,
    notice: Option<(String,bool)>,
}

impl SourceView
{
    /// @brief 속성 초안의 이탈을 취소하면 기존 출처 페이지와 뒤로 가기 초점을 보존한다.
    pub(super) fn return_focus(&self) -> gpui::FocusHandle
    {
        self.focus.handle()
    }
}

impl Workspace
{
    /// @brief 속성 초안을 유지하면서 같은 도체의 현재 출처 화면을 연다.
    pub(super) fn open_geometry_source(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let revision = self.project.head();
        match self.project.desktop_geometry_source(revision, editor.geometry)
        {
            Ok(report) =>
            {
                let focus = FocusTarget::new(48, window, cx);
                focus.focus(window, cx);
                let edits = editor.review_input(cx).map(|draft| edits::Edits::from_draft(editor.stage, draft));
                editor.renew_editor_controls();
                editor.source = Some(SourceView
                {
                    edits,
                    assumptions: assumptions::View::new(&self.project, revision, &report, window, cx),
                    report, revision, page: Page::Values, history: history::View::new(window, cx),
                    frame: Frame::new(), values: FocusTarget::new(51, window, cx),
                    focus, pdf_focus: FocusTarget::new(49, window, cx),
                    reader: reader::Reader::new(window, cx), picking: None, notice: None,
                });
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 이력 탭의 첫 조회에서만 부모 개정을 읽고 재진입 시 선택한 변경을 보존한다.
    fn open_geometry_source_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.geometry_properties
            && let Some(view) = &mut editor.source
        {
            if view.picking.is_some()
            {
                return;
            }
            view.frame = Frame::new();
            view.history.reopen();
            view.page = page;
            view.notice = None;
            if page == Page::History && view.history.page.is_null()
            {
                match self.project.desktop_geometry_history(view.revision, editor.geometry, 0)
                {
                    Ok(history) => view.history.page = history,
                    Err(error) => view.notice = Some((error.to_string(), true)),
                }
            }
            if page == Page::Values
            {
                view.values.focus(window, cx);
            }
            if page == Page::Assumptions
            {
                view.assumptions.heading.focus(window, cx);
            }
            if page == Page::History
            {
                view.history.heading.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 도체 속성 초안을 다시 만들지 않고 출처 진입 단추로 돌아간다.
    fn close_geometry_source(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = self.geometry_properties.as_mut()
        {
            editor.source = None;
            editor.renew_editor_controls();
            editor.source_entry.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 개인 파일 경로와 로컬 대조 결과는 보존 출처의 상세 사본에 삽입하지 않는다.
    fn copy_geometry_source(&mut self, cx: &mut Context<Self>)
    {
        let Some(view) = self.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut()) else
        {
            return;
        };
        if view.page == Page::History
        {
            return;
        }
        if let Ok(contents) = serde_json::to_string_pretty(&view.report)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(contents));
            view.notice = Some(("출처 상세를 복사했습니다.".to_owned(), false));
            cx.notify();
        }
    }
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[],Vec::as_slice)
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}
