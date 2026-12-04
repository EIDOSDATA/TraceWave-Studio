//! @brief 읽기 전용 기판 자료에서 검색 결과와 원문 출처를 확인한다.

use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Entity, Role, SharedString, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use std::path::Path;
use tracewave_core::Catalog;

const TYPES: [(&str, &str, &str); 5] = [
    ("stackups", "적층", "label"),
    ("observations", "관측치", "product"),
    ("products", "제품", "product"),
    ("sources", "출처", "title"),
    ("native_templates", "제조사 표", "template_key"),
];

/// @brief 현재 프로젝트의 변경 명령을 사용하지 않는 제조업체 자료 창이다.
pub(crate) struct CatalogView
{
    catalog: Catalog,
    query: Entity<Note>,
    publisher: Entity<Note>,
    kind: usize,
    page: Option<Value>,
    request: Option<Value>,
    detail: Option<Value>,
    draft: Option<Value>,
    failure: Option<String>,
}

impl CatalogView
{
    pub fn new(path: &Path, window: &mut Window, cx: &mut App) -> Self
    {
        let query = cx.new(|cx| Note::new("catalog-query", "검색어", cx));
        query.read(cx).focus.clone().focus(window, cx);
        let publisher = cx.new(|cx| Note::new("catalog-publisher", "발행 업체", cx));
        Self {
            catalog: Catalog::new(Some(path)), query, publisher, kind:0,
            page:None, request:None, detail:None, draft:None, failure:None,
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
        let Some(detail) = &self.detail else
        {
            return;
        };
        self.failure = None;
        self.draft = match self.catalog.stackup_draft(&json!({"entity":detail["entity"],"catalog_id":detail["catalog_id"],
            "id":detail["item"]["id"]}))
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
            .flex().flex_col().gap_2();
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
                });
            rows = rows.child(actions);
            if let Some(draft) = &self.draft
            {
                rows = rows.child(draft_panel(draft));
            }
            rows = rows
                .child(label("catalog-original-id", id.clone()))
                .child(label("catalog-original-digest", format!("SHA-256 {}", raw["sha256"].as_str().unwrap_or(""))))
                .child(label("catalog-original-text", raw["text"].as_str().unwrap_or("").to_owned()));
            if let Some(offset) = raw["next_offset"].as_u64()
            {
                rows = rows.child(control("catalog-next-fragment", "다음 원문", 19)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_original(&id, offset as usize, cx))));
            }
        }
        if let Some(error) = &self.failure
        {
            body = body.child(div().id("catalog-error").role(Role::Alert).aria_label(error.clone()).child(error.clone()));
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
            let text: SharedString = format!("{name} · {role} · {thickness}").into();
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
