//! @brief 읽기 전용 기판 자료에서 검색 결과와 원문 출처를 확인한다.

use crate::note::Note;
use crate::workspace::{Workspace, control, label, section_title};
use gpui::{App, Context, Entity, Role, ScrollHandle, SharedString, Window, div, point, prelude::*, px, rgb};
use serde_json::{Value, json};
use std::path::Path;
use tracewave_core::Catalog;
use uuid::Uuid;

mod material_editor;
mod port_editor;

use material_editor::MaterialEditor;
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
    command: Uuid,
    ports: Vec<ReviewPort>,
}

enum ReviewEditor
{
    Layer(LayerInput),
    Material(MaterialEditor),
    Port(PortEditor),
}

struct LayerInput
{
    key: String,
    name: String,
    thickness: Entity<Note>,
    reason: Entity<Note>,
    existing_layer: Option<Value>,
    material: Option<Value>,
    layer_choices: Vec<(Value,String)>,
    material_choices: Vec<(Value,String)>,
}

/// @brief 제조업체 자료를 읽고 후보 검토에서만 현재 프로젝트 편집에 접근한다.
pub(crate) struct CatalogView
{
    catalog: Catalog,
    workspace: Option<Entity<Workspace>>,
    query: Entity<Note>,
    publisher: Entity<Note>,
    kind: usize,
    page: Option<Value>,
    request: Option<Value>,
    detail: Option<Value>,
    draft: Option<Value>,
    review: Option<ProjectReview>,
    editor: Option<ReviewEditor>,
    scroll: ScrollHandle,
    applied: Option<Uuid>,
    failure: Option<String>,
}

impl CatalogView
{
    pub fn new(path: &Path, workspace: Option<Entity<Workspace>>, window: &mut Window, cx: &mut App) -> Self
    {
        let query = cx.new(|cx| Note::new("catalog-query", "검색어", cx));
        query.read(cx).focus.clone().focus(window, cx);
        let publisher = cx.new(|cx| Note::new("catalog-publisher", "발행 업체", cx));
        Self {
            catalog: Catalog::new(Some(path)), workspace, query, publisher, kind:0,
            page:None, request:None, detail:None, draft:None, review:None, editor:None, scroll:ScrollHandle::new(), applied:None, failure:None,
        }
    }

    fn start_search(&mut self, cx: &mut Context<Self>)
    {
        let mut input = json!({
            "entity":TYPES[self.kind].0,"query":self.query.read(cx).value().trim(),
            "limit":8,"include_total":true,
        });
        let publisher = self.publisher.read(cx).value().trim();
        if !publisher.is_empty()
        {
            input["filters"] = json!({"publisher":publisher});
        }
        self.show_page(input, cx);
    }

    fn show_page(&mut self, input: Value, cx: &mut Context<Self>)
    {
        self.detail = None;
        self.draft = None;
        self.review = None;
        self.editor = None;
        self.applied = None;
        self.failure = None;
        match self.catalog.search(input.clone())
        {
            Ok(page) =>
            {
                self.request = Some(input);
                self.page = Some(page);
            }
            Err(error) =>
            {
                self.page = None;
                self.request = None;
                self.failure = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn show_original(&mut self, record_id: &str, offset: usize, cx: &mut Context<Self>)
    {
        let Some(page) = &self.page else
        {
            return;
        };
        if self.detail.as_ref().is_none_or(|view| view["item"]["id"] != record_id)
        {
            self.draft = None;
            self.review = None;
            self.editor = None;
            self.applied = None;
        }
        self.failure = None;
        self.detail = match self.catalog.get(json!({
            "entity":page["entity"],"catalog_id":page["catalog_id"],"id":record_id,
            "raw_offset":offset,"raw_limit":1024,
        }))
        {
            Ok(detail) => Some(detail),
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                None
            }
        };
        cx.notify();
    }

    /// @brief 선택한 제조사 원문의 실제 층 순서와 두께 검토 사유를 읽는다.
    fn show_draft(&mut self, cx: &mut Context<Self>)
    {
        let Some(source) = self.source() else
        {
            return;
        };
        self.failure = None;
        self.review = None;
        self.editor = None;
        self.applied = None;
        self.draft = match self.catalog.stackup_draft(&source)
        {
            Ok(draft) => Some(draft),
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                None
            }
        };
        cx.notify();
    }

    fn source(&self) -> Option<Value>
    {
        self.detail.as_ref().map(|detail| json!({"entity":detail["entity"],"catalog_id":detail["catalog_id"],"id":detail["item"]["id"]}))
    }

    /// @brief 기존 원문을 현재 프로젝트 기준 개정에 고정한 후보로 표시한다.
    fn review_project(&mut self, cx: &mut Context<Self>)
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
                .filter_map(|port| ReviewPort::new(port, cx)).collect();
            Ok(ProjectReview {input,candidate,command:Uuid::new_v4(),ports})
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
            workspace.apply_pcb_review(&review.input,hash,review.command,&self.catalog,workspace_cx)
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

    /// @brief 선택한 후보층의 원문 키를 유지하고 두께, 기존 층과 재료에 대응한다.
    fn edit_layer(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(draft), Some(review), Some(workspace)) = (&self.draft, &self.review, &self.workspace) else
        {
            return;
        };
        let layer = &draft["layers"][index];
        let Some(key) = layer["key"].as_str().map(str::to_owned) else
        {
            return;
        };
        let name = layer["name"].as_str().unwrap_or(&key).to_owned();
        let context = match workspace.read(cx).pcb_selection_context()
        {
            Ok(context) => context,
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        if context["revision_id"] != review.input["expected_revision"]
        {
            self.failure = Some("E_CONFLICT 후보의 기준 개정이 바뀌었습니다. 원문을 다시 검토하십시오.".to_owned());
            cx.notify();
            return;
        }
        let specification = &review.input["specification"];
        let existing = &specification["thickness_overrides"][&key];
        let existing_layer = specification["layer_ids"].get(&key).cloned();
        let material = specification["material_assignments"].get(&key).cloned();
        let layer_choices = context["layers"].as_array().into_iter().flatten().filter(|old| old["role"] == layer["role"])
            .filter_map(|old| Some((old["id"].clone(),format!("{} ({}층)",old["name"].as_str()?,old["order"].as_u64()?+1))))
            .collect();
        let material_choices = context["materials"].as_array().into_iter().flatten()
            .filter_map(|material| Some((material["id"].clone(),material["name"].as_str()?.to_owned()))).collect();
        let millimeters = existing["value_mm"].as_f64().map(|value| value.to_string()).unwrap_or_default();
        let why = existing["reason"].as_str().unwrap_or_default().to_owned();
        let thickness = cx.new(|cx| Note::new("catalog-layer-thickness","두께 mm · 비우면 미정",cx).with_value(millimeters));
        let reason = cx.new(|cx| Note::new("catalog-layer-reason","두께 변경 근거",cx).with_value(why));
        thickness.read(cx).focus.clone().focus(window,cx);
        self.editor = Some(ReviewEditor::Layer(LayerInput {key,name,thickness,reason,existing_layer,material,layer_choices,material_choices}));
        self.failure = None;
        cx.notify();
    }

    /// @brief 값과 근거를 후보에 반영하고 새 검토 해시를 받는다.
    fn review_layer(&mut self, cx: &mut Context<Self>)
    {
        let (Some(ReviewEditor::Layer(edit)), Some(review)) = (&self.editor,&self.review) else
        {
            return;
        };
        let value = edit.thickness.read(cx).value().trim();
        let reason = edit.reason.read(cx).value();
        let result = (|| -> tracewave_core::Result<Value> {
            let mut input = review.input.clone();
            let specification = &mut input["specification"];
            if !value.is_empty() || !reason.trim().is_empty()
            {
                let millimeters = if value.is_empty()
                {
                    None
                }
                else
                {
                    Some(value.parse::<f64>().ok().filter(|value| value.is_finite() && *value > 0.0)
                        .ok_or(tracewave_core::Error::Schema("층의 두께는 양의 유한한 mm 수치여야 합니다."))?)
                };
                specification["thickness_overrides"][&edit.key] = json!({"value_mm":millimeters,"reason":reason});
            }
            for (field, choice) in [("layer_ids", &edit.existing_layer), ("material_assignments", &edit.material)]
            {
                if let Some(choice) = choice
                {
                    specification[field][&edit.key] = choice.clone();
                }
                else if let Some(entries) = specification.get_mut(field).and_then(Value::as_object_mut)
                {
                    entries.remove(&edit.key);
                }
            }
            Ok(input)
        })();
        if self.review_changes(result, cx)
        {
            self.editor = None;
        }
    }

    /// @brief 같은 프로젝트 기록자의 미리보기로 후보와 해시를 다시 계산한다.
    fn review_changes(&mut self, edited: tracewave_core::Result<Value>, cx: &mut Context<Self>) -> bool
    {
        let (Some(review), Some(workspace)) = (&mut self.review,&self.workspace) else
        {
            return false;
        };
        let result = edited.and_then(|input| workspace.read(cx).review_pcb_input(&input,&self.catalog)
            .map(|candidate| (input,candidate)));
        let succeeded = match result
        {
            Ok((input,candidate)) =>
            {
                review.input = input;
                review.candidate = candidate;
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
        let editor = PortEditor::new(index,port,review.input.pointer("/specification/port_updates"),self.scroll.offset(),window,cx);
        self.scroll.set_offset(point(px(0.),px(0.)));
        self.editor = Some(ReviewEditor::Port(editor));
        self.failure = None;
        cx.notify();
    }

    fn review_port(&mut self, restore_original: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(ReviewEditor::Port(editor)),Some(review)) = (&self.editor,&self.review) else
        {
            return;
        };
        let port = &review.ports[editor.index];
        let result = editor.update(&review.input,port,restore_original,cx);
        if self.review_changes(result,cx)
        {
            self.close_editor(window,cx);
        }
    }

    /// @brief 현재 프로젝트의 층과 관측 원문을 각각 고정해 새 재료의 후보를 설정한다.
    fn edit_material(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(detail),Some(workspace)) = (&self.detail,&self.workspace) else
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
    fn review_material(&mut self, cx: &mut Context<Self>)
    {
        let (Some(ReviewEditor::Material(editor)),Some(workspace)) = (&self.editor,&self.workspace) else
        {
            return;
        };
        let result = editor.input(cx).and_then(|input| workspace.read(cx).review_pcb_input(&input,&self.catalog)
            .map(|candidate| (input,candidate)));
        match result
        {
            Ok((input,candidate)) =>
            {
                self.review = Some(ProjectReview {input,candidate,command:Uuid::new_v4(),ports:Vec::new()});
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
            review.ports[editor.index].focus.clone().focus(window,cx);
        }
        self.editor = None;
        self.failure = None;
        cx.notify();
    }
}

impl Render for CatalogView
{
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        let kinds = TYPES.iter().enumerate().map(|(index, (_, name, _))| {
            div().id(("catalog-kind", index)).accessibility_id(format!("catalog-kind-{index}")).role(Role::Tab)
                .aria_label(*name).aria_selected(index == self.kind).tab_index(1 + index as isize)
                .focus(|style| style.border_color(rgb(0x125ba3)))
                .border_1().border_color(rgb(0x8298aa)).px_2().py_1().rounded(px(4.))
                .bg(rgb(if index == self.kind { 0xdceaf8 } else { 0xf8fafc })).cursor_pointer()
                .child(*name).on_click(cx.listener(move |this, _, _, cx| {
                    this.kind = index;
                    this.start_search(cx);
                }))
        }).collect::<Vec<_>>();
        let mut body = super::panel()
            .child(super::heading("catalog-title", SharedString::from("기판 설정 / 제조업체 자료")))
            .child(div().id("catalog-kinds").role(Role::TabList).aria_label("자료 종류").flex().gap_2().children(kinds))
            .child(div().w_full().grid().grid_cols(2).gap_3().child(self.publisher.clone()).child(self.query.clone()))
            .child(div().flex().gap_2()
                .child(control("catalog-search", "검색", 7).on_click(cx.listener(|this, _, _, cx| this.start_search(cx))))
                .child(control("catalog-close", "닫기", 8).on_click(|_, window, _| window.remove_window())));
        let mut rows = div().id("catalog-results").w_full().flex_1().min_h_0().overflow_y_scroll()
            .track_scroll(&self.scroll).flex().flex_col().gap_2();
        if let (Some(ReviewEditor::Port(editor)), Some(review)) = (&self.editor, &self.review)
        {
            rows = rows.child(editor.panel(&review.ports[editor.index],cx));
        }
        if let Some(ReviewEditor::Material(editor)) = &self.editor
        {
            rows = rows.child(editor.panel(cx));
        }
        if let Some(page) = &self.page
        {
            let total = page["total_count"].as_u64().unwrap_or(0);
            rows = rows.child(label("catalog-count", format!("검색 결과 {total}건")));
            if let Some(items) = page["items"].as_array()
            {
                for (index, item) in items.iter().enumerate()
                {
                    let Some(id) = item["id"].as_str().map(str::to_owned) else
                    {
                        continue;
                    };
                    let name = item[TYPES[self.kind].2].as_str().unwrap_or(&id);
                    let publisher = item["publisher"].as_str().unwrap_or("");
                    let title: SharedString = format!("{publisher} · {name}").into();
                    rows = rows.child(div().id(("catalog-record", index)).accessibility_id(format!("catalog-record-{index}"))
                        .role(Role::Button).aria_label(title.clone()).tab_index(9 + index as isize)
                        .focus(|style| style.border_color(rgb(0x125ba3)))
                        .border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
                        .cursor_pointer().px_2().py_1().child(title)
                        .on_click(cx.listener(move |this, _, _, cx| this.show_original(&id, 0, cx))));
                }
            }
            if let Some(offset) = page["next_offset"].as_u64()
            {
                let mut next = self.request.clone().expect("목록 조회 입력을 보존합니다.");
                next["catalog_id"] = page["catalog_id"].clone();
                next["offset"] = json!(offset);
                rows = rows.child(control("catalog-next", "다음 결과", 17)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_page(next.clone(), cx))));
            }
        }
        if let Some(detail) = &self.detail
        {
            let raw = &detail["raw"];
            let id = detail["item"]["id"].as_str().unwrap_or("").to_owned();
            let actions = div().flex().items_center().gap_3().child(section_title("원문"))
                .when(matches!(detail["entity"].as_str(), Some("native_templates" | "observations")), |actions| {
                    actions.child(control("catalog-open-draft", "적층 초안 보기", 18)
                        .on_click(cx.listener(|this, _, _, cx| this.show_draft(cx))))
                })
                .when(detail["entity"] == "observations" && self.workspace.is_some() && self.editor.is_none(), |actions| {
                    actions.child(control("catalog-edit-material", "관측 물성으로 재료 검토", 19)
                        .on_click(cx.listener(|view, _, window, cx| view.edit_material(window,cx))))
                })
                .when(self.draft.is_some() && self.workspace.is_some() && self.review.is_none() && self.editor.is_none(), |actions| {
                    actions.child(control("catalog-review-project", "현재 프로젝트 후보 검토", 19)
                        .on_click(cx.listener(|this, _, _, cx| this.review_project(cx))))
                })
                .when(self.editor.is_none() && self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true), |actions| {
                    actions.child(control("catalog-apply-project", "검토한 후보 채택", 20)
                        .on_click(cx.listener(|this, _, _, cx| this.apply_project(cx))))
                });
            rows = rows.child(actions);
            if let Some(revision) = self.applied
            {
                rows = rows.child(label("catalog-applied-revision", format!("채택 개정 {revision} · 본창에서 저장")));
            }
            if let Some(review) = &self.review
            {
                if let Some(ReviewEditor::Layer(layer)) = &self.editor
                {
                    rows = rows.child(div().id("catalog-layer-input").role(Role::Group).aria_label("층 설정")
                        .flex().flex_col().gap_2().child(label("catalog-layer-input-name",layer.name.clone()))
                        .child(div().grid().grid_cols(2).gap_3().child(layer.thickness.clone()).child(layer.reason.clone()))
                        .child(layer_choices(layer,cx))
                        .child(div().flex().gap_2().child(control("catalog-review-layer", "층 변경 검토", 22)
                            .on_click(cx.listener(|view, _, _, cx| view.review_layer(cx))))
                            .child(control("catalog-close-layer", "이전 후보로 돌아가기", 23)
                                .on_click(cx.listener(|view, _, window, cx| view.close_editor(window,cx))))));
                }
                if review.input["specification"]["source"].is_null()
                {
                    rows = rows.child(material_editor::review_panel(&review.candidate,&review.input));
                }
                else
                {
                    rows = rows.child(project_panel(review,self.editor.is_none(),cx));
                }
            }
            else if let Some(draft) = &self.draft
            {
                rows = rows.child(draft_panel(draft));
            }
            rows = rows
                .child(label("catalog-original-id", id.clone()))
                .child(label("catalog-original-digest", format!("SHA-256 {}", raw["sha256"].as_str().unwrap_or(""))))
                .child(label("catalog-original-text", raw["text"].as_str().unwrap_or("").to_owned()));
            if let Some(offset) = raw["next_offset"].as_u64()
            {
                rows = rows.child(control("catalog-next-fragment", "다음 원문", 21)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_original(&id, offset as usize, cx))));
            }
        }
        if let Some(error) = &self.failure
        {
            body = body.child(div().id("catalog-error").accessibility_id("catalog-error").role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        body.child(rows)
    }
}

/// @brief 아래에서 위 순서의 층, 미정값과 제조 원문의 검토 이유를 읽기 가능한 항목으로 표시한다.
fn draft_panel(draft: &Value) -> gpui::Stateful<gpui::Div>
{
    let mut view = div().id("catalog-draft").accessibility_id("catalog-draft").role(Role::Group)
        .aria_label("원문 적층 초안").flex().flex_col().gap_1().border_1().rounded(px(4.))
        .border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_2()
        .child(section_title("원문 적층 초안"));
    if let Some(nominal) = draft["nominal_thickness_mm"].as_f64()
    {
        view = view.child(label("catalog-draft-nominal",format!("원문 공칭 두께 {nominal} mm")));
    }
    if let Some(layers) = draft["layers"].as_array().filter(|layers| !layers.is_empty())
    {
        view = view.child(label("catalog-draft-order", "아래에서 위 순서".to_owned()));
        for (index, layer) in layers.iter().enumerate()
        {
            let text = layer_text(layer);
            view = view.child(div().id(("catalog-draft-layer",index)).accessibility_id(format!("catalog-draft-layer-{index}"))
                .role(Role::Label).aria_value(text.clone()).child(text));
        }
    }
    if let Some(issues) = draft["issues"].as_array()
    {
        for (index, issue) in issues.iter().enumerate()
        {
            if let Some(message) = issue["message"].as_str()
            {
                let text: SharedString = message.to_owned().into();
                view = view.child(div().id(("catalog-draft-issue",index)).accessibility_id(format!("catalog-draft-issue-{index}"))
                    .role(Role::Label).aria_value(text.clone()).child(text));
            }
        }
    }
    view
}

fn project_panel(review: &ProjectReview, show_controls: bool, cx: &mut Context<CatalogView>) -> gpui::Stateful<gpui::Div>
{
    let candidate = &review.candidate;
    let changes = &candidate["changes"]["stackup"];
    let count = |key: &str| changes[key].as_array().map_or(0,Vec::len);
    let additions = count("added");
    let removals = count("removed");
    let changed = count("changed");
    let mut view = div().id("catalog-project-review").accessibility_id("catalog-project-review").role(Role::Group)
        .aria_label("프로젝트 적층 후보").flex().flex_col().gap_1().border_1().rounded(px(4.))
        .border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_2()
        .child(section_title("프로젝트 적층 후보"))
        .child(label("catalog-project-changes",format!("추가 {additions}층 · 제거 {removals}층 · 수정 {changed}층")));
    if !review.ports.is_empty()
    {
        let updates = review.input.pointer("/specification/port_updates");
        view = view.child(port_editor::port_list(&review.ports,updates,show_controls,cx));
    }
    if let Some(layers) = candidate["candidate_layers"].as_array()
    {
        for (index,layer) in layers.iter().enumerate()
        {
            let text = layer_text(layer);
            let row = div().flex().items_center().gap_3().child(div().id(("catalog-project-layer",index))
                .accessibility_id(format!("catalog-project-layer-{index}")).role(Role::Label).aria_value(text.clone()).child(text))
                .when(show_controls, |row| row.child(div().id(("catalog-edit-layer",index))
                    .accessibility_id(format!("catalog-edit-layer-{index}")).role(Role::Button).tab_index(30+index as isize)
                    .aria_label(format!("{} 층 설정",layer["name"].as_str().unwrap_or("층")))
                    .border_1().border_color(rgb(0x8298aa)).px_2().py_0p5().rounded(px(4.)).cursor_pointer()
                    .focus(|style| style.border_color(rgb(0x125ba3))).child("층 설정")
                    .on_click(cx.listener(move |view, _, window, cx| view.edit_layer(index,window,cx)))));
            view = view.child(row);
        }
    }
    if let Some(issues) = candidate["issues"].as_array()
    {
        for (index,issue) in issues.iter().enumerate()
        {
            if let Some(message) = issue["message"].as_str()
            {
                let text: SharedString = message.to_owned().into();
                view = view.child(div().id(("catalog-project-issue",index)).accessibility_id(format!("catalog-project-issue-{index}"))
                    .role(Role::Label).aria_value(text.clone()).child(text));
            }
        }
    }
    view
}

fn layer_choices(layer: &LayerInput, cx: &mut Context<CatalogView>) -> gpui::Div
{
    let mut panel = div().flex().flex_col().gap_1();
    for (material, options, active) in [(false,&layer.layer_choices,&layer.existing_layer),(true,&layer.material_choices,&layer.material)]
    {
        if options.is_empty()
        {
            continue;
        }
        let id = if material {"catalog-layer-material"} else {"catalog-layer-map"};
        let heading = if material {"재료 대응"} else {"기존 층 대응"};
        let fallback = if material {"기존 재료 연결 유지"} else {"새 층"};
        let mut choices = vec![(None,fallback.to_owned())];
        choices.extend(options.iter().map(|(id,name)| (Some(id.clone()),name.clone())));
        if material
        {
            choices.push((Some(Value::Null),"재료 지정 해제".to_owned()));
        }
        let mut row = div().flex().flex_wrap().gap_1();
        for (index,(selection,name)) in choices.into_iter().enumerate()
        {
            let selected = selection == *active;
            let accessibility_name = if selected {format!("{name} 선택됨")} else {name.clone()};
            row = row.child(div().id((id,index)).accessibility_id(format!("{id}-{index}"))
                .role(Role::Button).aria_label(accessibility_name).tab_index(30+index as isize+if material {256} else {0})
                .px_2().py_0p5().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
                .focus(|style| style.border_color(rgb(0x125ba3))).bg(rgb(if selected {0xdceaf8} else {0xf8fafc})).cursor_pointer()
                .child(name).on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(ReviewEditor::Layer(layer)) = &mut view.editor
                    {
                        if material
                        {
                            layer.material = selection.clone();
                        }
                        else
                        {
                            layer.existing_layer = selection.clone();
                        }
                        cx.notify();
                    }
                })));
        }
        panel = panel.child(section_title(heading)).child(row);
    }
    panel
}

fn layer_text(layer: &Value) -> SharedString
{
    let name = layer["name"].as_str().unwrap_or("");
    let role = match layer["role"].as_str()
    {
        Some("conductor") => "도체",
        Some("dielectric") => "유전체",
        Some("coating") => "피복",
        Some("adhesive") => "접착층",
        Some("air") => "공기",
        _ => "역할 미정",
    };
    let thickness = layer["thickness_mm"].as_f64().map_or_else(|| "두께 미정".to_owned(), |value| format!("{value} mm"));
    format!("{name} · {role} · {thickness}").into()
}
