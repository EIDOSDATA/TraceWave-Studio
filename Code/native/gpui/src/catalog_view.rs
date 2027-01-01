//! @brief 읽기 전용 기판 자료에서 검색 결과와 원문 출처를 확인한다.

use crate::note::Note;
use crate::workspace::{Workspace, control, label, section_title};
use gpui::{AppContext, Context, Entity, ScrollHandle, Window, point, px};
use serde_json::{Value, json};
use std::path::Path;
use tracewave_core::Catalog;
use uuid::Uuid;

mod connection;
mod layer_editor;
mod layout;
mod review;
mod section;
mod linked;
mod visit;
mod departure;
mod search;
mod records;
mod stack_caption;
mod material_editor;
mod port_editor;

use connection::Connection;
use departure::{Decision, Destination};
use layer_editor::LayerInput;
use material_editor::MaterialEditor;
use review::ReviewId;
use port_editor::{PortEditor, ReviewPort};

const TYPES: [(&str, &str, &str); 5] = [
    ("stackups", "적층", "label"),
    ("observations", "관측치", "product"),
    ("products", "제품", "product"),
    ("sources", "출처", "title"),
    ("native_templates", "제조사 표", "template_key"),
];

struct ProjectReview
{
    input: Value,
    candidate: Value,
    id: ReviewId,
    ports: Vec<ReviewPort>,
    deferred: material_editor::Deferred,
    comparison: Option<review::Comparison>,
}

enum ReviewEditor
{
    Layer(LayerInput),
    Material(MaterialEditor),
    Port(PortEditor),
}

/// @brief 제조업체 자료를 읽고 후보 검토에서만 현재 프로젝트 편집에 접근한다.
pub(crate) struct CatalogView
{
    catalog: Catalog,
    connection: Connection,
    layers: Entity<Note>,
    previous: Vec<u64>,
    results: ScrollHandle,
    record_focus: records::RecordFocus,
    decision: Option<Decision>,
    workspace: Option<Entity<Workspace>>,
    query: Entity<Note>,
    publisher: Entity<Note>,
    kind: usize,
    page: Option<Value>,
    page_id: Uuid,
    request: Option<Value>,
    detail: Option<visit::Visit>,
    draft: Option<Value>,
    review: Option<ProjectReview>,
    editor: Option<ReviewEditor>,
    scroll: ScrollHandle,
    applied: Option<Uuid>,
    failure: Option<String>,
}

impl CatalogView
{
    /// @brief 환경 경로가 없을 때도 자료를 명시적으로 연결할 수 있다.
    pub fn new(path: Option<&Path>, workspace: Option<Entity<Workspace>>, window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        let catalog = Catalog::new(path);
        let connection = Connection::new(path, &catalog, cx);
        let query = cx.new(|cx| Note::new("catalog-query", "검색어", cx));
        let publisher = cx.new(|cx| Note::new("catalog-publisher", "발행 업체", cx));
        let layers = cx.new(|cx| Note::new("catalog-layers", "도체 층수", cx));
        for field in [&query, &publisher, &layers]
        {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        let first = if connection.editing
        {
            &connection.path
        }
        else
        {
            &query
        };
        first.read(cx).focus.clone().focus(window, cx);
        Self {
            catalog, connection, workspace, query, publisher, layers,
            previous: Vec::new(), results: ScrollHandle::new(), decision: None,
            record_focus: records::RecordFocus::new(window, cx),
            kind: 0, page: None, page_id: Uuid::new_v4(), request: None, detail: None, draft: None, review: None,
            editor: None, scroll: ScrollHandle::new(), applied: None, failure: None,
        }
    }

    /// @brief 원문 조회가 성공한 경우에만 자료를 전환하며, 같은 원문의 조각은 편집 중에도 읽을 수 있다.
    fn show_original(&mut self, record_id: &str, offset: usize, cx: &mut Context<Self>)
    {
        let Some(page) = &self.page else
        {
            return;
        };
        let entity = self.source_data().filter(|detail| detail["item"]["id"] == record_id)
            .map(|detail| &detail["entity"]).unwrap_or(&page["entity"]);
        match self.catalog.get(json!({
            "entity":entity, "catalog_id":page["catalog_id"], "id":record_id,
            "raw_offset":offset, "raw_limit":1024,
        }))
        {
            Ok(detail) =>
            {
                if self.source_data().is_none_or(|view| view["item"]["id"] != record_id)
                {
                    self.draft = None;
                    self.review = None;
                    self.editor = None;
                    self.applied = None;
                    self.scroll.set_offset(Default::default());
                }
                self.detail = Some(visit::Visit::open(detail));
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 선택한 원문에서 초안을 만들 수 없을 때는 마지막 정상 후보를 보존한다.
    fn show_draft(&mut self, cx: &mut Context<Self>)
    {
        let Some(source) = self.source() else
        {
            return;
        };
        match self.catalog.stackup_draft(&source)
        {
            Ok(draft) =>
            {
                self.review = None;
                self.editor = None;
                self.applied = None;
                self.draft = Some(draft);
                self.failure = None;
                self.scroll.set_offset(Default::default());
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    fn source(&self) -> Option<Value>
    {
        self.source_data().map(|detail| json!({"entity":detail["entity"],"catalog_id":detail["catalog_id"],"id":detail["item"]["id"]}))
    }

    /// @brief 기존 원문을 현재 프로젝트 기준 개정에 고정한 후보로 표시한다.
    fn review_project(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(source), Some(workspace)) = (self.source(), self.workspace.as_ref()) else
        {
            return;
        };
        self.failure = None;
        self.applied = None;
        self.editor = None;
        let result = (|| -> tracewave_core::Result<ProjectReview> {
            let project = workspace.read(cx);
            let (input,candidate) = project.review_pcb_source(&source,&self.catalog)?;
            let context = project.pcb_selection_context()?;
            let ports = context["ports"].as_array().into_iter().flatten()
                .filter_map(|port| ReviewPort::new(port, window, cx)).collect();
            let comparison = Some(review::Comparison::new(&context, &candidate, window, cx));
            Ok(ProjectReview { input, candidate, id: ReviewId::new(), ports, comparison, deferred: Default::default() })
        })();
        self.review = match result
        {
            Ok(review) => Some(review),
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                None
            }
        };
        cx.notify();
    }

    /// @brief 버튼으로 확정된 검토만 같은 작업 영역 기록자에 전달한다.
    fn apply_project(&mut self, cx: &mut Context<Self>)
    {
        if self.editor.is_some()
        {
            return;
        }
        let (Some(workspace), Some(review)) = (&self.workspace, &self.review) else
        {
            return;
        };
        let Some(hash) = review.candidate["preview_hash"].as_str().filter(|_| review.candidate["can_apply"] == true) else
        {
            return;
        };
        self.failure = None;
        match workspace.update(cx, |workspace, workspace_cx| {
            workspace.apply_pcb_review(&review.input,hash,review.id.command,&self.catalog,workspace_cx)
        })
        {
            Ok(revision) =>
            {
                self.applied = Some(revision);
                self.review = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 같은 프로젝트 기록자의 미리보기로 후보와 해시를 다시 계산한다.
    fn review_changes(&mut self, edited: tracewave_core::Result<Value>, cx: &mut Context<Self>) -> bool
    {
        let (Some(review), Some(workspace)) = (&mut self.review,&self.workspace) else
        {
            return false;
        };
        let result = edited.and_then(|input| workspace.read(cx).review_pcb_changes(&input, &self.catalog)
            .map(|(candidate, surfaces)| (input, candidate, surfaces)));
        let succeeded = match result
        {
            Ok((input, candidate, surfaces)) =>
            {
                for port in &mut review.ports
                {
                    port.refresh(&candidate["issues"], &surfaces);
                }
                review.input = input;
                review.candidate = candidate;
                review.id.advance();
                self.failure = None;
                true
            }
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                false
            }
        };
        cx.notify();
        succeeded
    }

    /// @brief 기준 개정의 접면이나 이전에 검토한 후보 좌표를 편집기에 표시한다.
    fn edit_port(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some((review,port)) = self.review.as_ref().and_then(|review| review.ports.get(index).map(|port| (review,port))) else
        {
            return;
        };
        let mut editor = PortEditor::new(index, port, review.input.pointer("/specification/port_updates"), self.scroll.offset(), window, cx);
        if let Some(workspace) = &self.workspace
            && let Some(revision) = review.input["expected_revision"].as_str().and_then(|id| Uuid::parse_str(id).ok())
        {
            editor.reference = workspace.read(cx).pcb_reference_scene(revision).ok();
        }
        self.scroll.set_offset(point(px(0.),px(0.)));
        self.editor = Some(ReviewEditor::Port(editor));
        self.failure = None;
        cx.notify();
    }

    fn review_port(&mut self, restore_original: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        let (Some(ReviewEditor::Port(editor)),Some(review)) = (&mut self.editor,&self.review) else
        {
            return;
        };
        let port = &review.ports[editor.index];
        let result = editor.update(&review.input, port, restore_original, window, cx);
        if self.review_changes(result,cx)
        {
            self.close_editor(window,cx);
        }
    }

    /// @brief 현재 프로젝트의 층과 관측 원문을 각각 고정해 새 재료의 후보를 설정한다.
    fn edit_material(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(detail),Some(workspace)) = (self.source_data(),&self.workspace) else
        {
            return;
        };
        match workspace.read(cx).pcb_selection_context()
        {
            Ok(context) =>
            {
                let previous = self.review.as_ref()
                    .filter(|review| review.input["specification"]["source"].is_null())
                    .map(|review| &review.input);
                match MaterialEditor::new(detail,&context,previous,&self.catalog,window,cx)
                {
                    Ok(editor) =>
                    {
                        if let Some(review) = &self.review
                        {
                            editor.restore_deferred(&review.deferred, cx);
                        }
                        if previous.is_none()
                        {
                            self.review = None;
                        }
                        self.editor = Some(ReviewEditor::Material(editor));
                        self.scroll.set_offset(point(px(0.),px(0.)));
                        self.failure = None;
                    }
                    Err(error) => self.failure = Some(error.to_string()),
                }
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 기존 적층의 형상과 두께를 둔 채 물성 후보를 같은 코어에서 미리 본다.
    fn review_material(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        let (Some(ReviewEditor::Material(editor)), Some(workspace)) = (&mut self.editor, &self.workspace) else
        {
            return;
        };
        self.failure = None;
        let Some(input) = editor.prepare(window, cx) else
        {
            return;
        };
        let result = workspace.read(cx).review_pcb_input(&input, &self.catalog)
            .map(|candidate| (input, candidate));
        match result
        {
            Ok((input,candidate)) =>
            {
                let deferred = editor.deferred(cx);
                self.review = Some(ProjectReview
                {
                    input,
                    candidate,
                    id: ReviewId::new(),
                    ports: Vec::new(),
                    comparison: None,
                    deferred,
                });
                self.query.read(cx).focus.clone().focus(window, cx);
                self.scroll.set_offset(Default::default());
                self.draft = None;
                self.applied = None;
                self.editor = None;
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let (Some(ReviewEditor::Port(editor)),Some(review)) = (&self.editor,&self.review)
        {
            self.scroll.set_offset(editor.previous_scroll);
            review.ports[editor.index].restore_focus(window, cx);
        }
        self.editor = None;
        self.failure = None;
        cx.notify();
    }
}
