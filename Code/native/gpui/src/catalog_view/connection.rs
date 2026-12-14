//! @brief 명시한 제조업체 자료만 열고 연결 경로는 현재 자료 창 안에 둔다.

use super::{CatalogView, Destination};
use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Div, Entity, Window, div, prelude::*};
use serde_json::Value;
use std::path::Path;
use tracewave_core::Catalog;

pub(super) struct Connection
{
    pub(super) path: Entity<Note>,
    pub(super) editing: bool,
    saved_path: String,
    status: Value,
}

impl Connection
{
    pub(super) fn new(file: Option<&Path>, source: &Catalog, cx: &mut App) -> Self
    {
        let text = file.map(|path| path.display().to_string()).unwrap_or_default();
        let path = cx.new(|cx| Note::new("catalog-path", "제조업체 자료 SQLite 파일 경로", cx).with_value(text.clone()));
        let status = source.status();
        Self { path, saved_path: text, editing: status["available"] != true, status }
    }

    fn message(&self) -> String
    {
        match self.status["state"].as_str()
        {
            Some("ready") => format!("읽기 전용 · 자료 개정 {}", self.status["catalog_id"].as_str().unwrap_or("미정")),
            Some("missing") => "제조업체 자료 파일을 찾을 수 없습니다.".to_owned(),
            Some("invalid") => "파일을 읽을 수 없습니다. 제조업체 자료의 형식을 확인해 주세요.".to_owned(),
            _ => "제조업체 자료를 연결하면 원문과 적층 후보를 검색할 수 있습니다.".to_owned(),
        }
    }
}

impl CatalogView
{
    /// @brief 교체 파일의 검증이 끝나기 전까지 검색·원문과 이전 연결을 보관한다.
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.review.is_some() || self.editor.is_some() || !self.committed(window, cx)
        {
            return;
        }
        let file = self.connection.path.read(cx).value().trim();
        let source = Catalog::new((!file.is_empty()).then_some(Path::new(file)));
        let status = source.status();
        if status["available"] != true
        {
            let reason = status["diagnostic"]["message"].as_str().unwrap_or("자료 파일 경로를 입력해 주세요.");
            self.failure = Some(format!("연결 실패 · {reason}"));
            self.connection.path.read(cx).focus.clone().focus(window, cx);
        }
        else
        {
            self.connection.saved_path = file.to_owned();
            self.catalog = source;
            self.connection.status = status;
            self.page = None;
            self.request = None;
            self.previous.clear();
            self.detail = None;
            self.draft = None;
            self.applied = None;
            self.close_connection(window, cx);
        }
        cx.notify();
    }

    fn close_connection(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.committed(window, cx)
        {
            self.failure = None;
            self.connection.editing = false;
            let path = self.connection.saved_path.clone();
            self.connection.path.update(cx, |input, cx| input.replace_value(&path, cx));
            self.query.read(cx).focus.clone().focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn connection_panel(&self, cx: &mut Context<Self>) -> Div
    {
        crate::panel()
            .child(section_title("제조업체 자료 연결"))
            .child(label("catalog-status", self.connection.message()))
            .child("선택한 색인은 읽기 전용으로 엽니다. 이 창을 닫으면 입력한 경로는 저장되지 않습니다.")
            .child(div().w_full().child(self.connection.path.clone()))
            .when_some(self.failure.clone(), |body, message| body.child(label("catalog-error", message)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("catalog-connect", "자료 검사 후 연결", 1)
                    .on_click(cx.listener(|view, _, window, cx| view.connect(window, cx))))
                .when(self.connection.status["available"] == true, |row|
                {
                    row.child(control("catalog-cancel-connection", "기존 연결 유지", 2)
                        .on_click(cx.listener(|view, _, window, cx| view.close_connection(window, cx))))
                })
                .child(control("catalog-close", "닫기", 3)
                    .on_click(cx.listener(|view, _, window, cx| view.request(Destination::Close, window, cx)))))
    }

    pub(super) fn source_info(&self, cx: &mut Context<Self>) -> Div
    {
        let target = if let Some(review) = &self.review
        {
            format!("미채택 · 기준 개정 {}", review.input["expected_revision"].as_str().unwrap_or("미정"))
        }
        else if self.workspace.is_some()
        {
            "프로젝트 연결됨 · 검색과 검토만으로 설계가 바뀌지 않습니다.".to_owned()
        }
        else
        {
            "원문 열람 중 · 본창에서 프로젝트를 열면 현재 원문을 검토할 수 있습니다.".to_owned()
        };
        let status = self.page.as_ref().and_then(|page| page["catalog_id"].as_str())
            .map(|id| format!("읽기 전용 · 자료 개정 {id}")).unwrap_or_else(|| self.connection.message());
        div().flex().flex_col().gap_1()
            .child(label("catalog-target", target))
            .child(label("catalog-status", status))
            .when(self.editor.is_none() && self.review.is_none(), |row|
            {
                row.child(control("catalog-change-connection", "자료 경로 변경", 8)
                    .on_click(cx.listener(|view, _, window, cx|
                    {
                        if view.committed(window, cx)
                        {
                            view.connection.editing = true;
                            view.failure = None;
                            view.connection.path.read(cx).focus.clone().focus(window, cx);
                            cx.notify();
                        }
                    })))
            })
    }
}
