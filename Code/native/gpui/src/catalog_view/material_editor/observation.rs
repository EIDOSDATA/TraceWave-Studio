//! @brief 재료 물성의 관측 검색은 같은 원문을 다시 찾아도 이전 결과의 단추를 만료한다.

use super::{CatalogView, Entry, FIELDS, MaterialEditor, Mode, Note, ReviewEditor, observation_detail, observation_label, option};
use crate::scroll_target::Target;
use crate::workspace::{control, label};
use gpui::{AppContext, Context, Div, Role, ScrollHandle, Stateful, Window, div, prelude::*};
use serde_json::{Value, json};
use uuid::Uuid;

const LIMIT: usize = 5;

/// @brief 편집 탭마다 검색 결과를 별도로 두고 같은 위치에 표시된 행과 다음 쪽을 구분한다.
struct Page
{
    id: Uuid,
    query: String,
    data: Value,
}

impl Page
{
    /// @brief 조회가 성공한 시점에만 새로운 검색 결과를 만든다.
    fn new(query: String, data: Value) -> Self
    {
        Self { id: Uuid::new_v4(), query, data }
    }

    /// @brief 이미 교체된 행의 요청은 현재 화면의 같은 순번에 전달하지 않는다.
    fn record(&self, id: Uuid, index: usize) -> Option<&str>
    {
        if id != self.id || index >= LIMIT
        {
            return None;
        }
        self.data["items"][index]["id"].as_str()
    }
}

pub(super) struct ObservationSearch
{
    pub(super) query: Entry,
    open: bool,
    pub(super) adopt: Target,
    opener: Target,
    submit: Target,
    next: Target,
    rows: [Target; LIMIT],
    page: Option<Page>,
}

impl ObservationSearch
{
    /// @brief 검색 입력과 결과의 키보드 순서를 화면 배치와 일치시킨다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let query = cx.new(|cx| Note::new("catalog-material-observation-query", "관측 제품 또는 기록 ID", cx)
            .with_tab_index(38));
        let query = Entry::new(query, window, cx);
        let mut target = |order|
        {
            let focus = cx.focus_handle().tab_index(order).tab_stop(true);
            Target::new(focus, window, cx)
        };
        Self {
            query, open: false, page: None,
            adopt: target(31), opener: target(38), submit: target(39), next: target(40),
            rows: std::array::from_fn(|index| target(41 + index as isize)),
        }
    }

    /// @brief 검색어는 유지하고 방금 닫은 탭의 결과와 다음 쪽 명령만 정리한다.
    pub(super) fn close(&mut self)
    {
        self.open = false;
        self.page = None;
    }
}

impl MaterialEditor
{
    /// @brief 관측 검색을 열면 입력칸에 초점을 두고 작은 창에서도 각 검색 결과를 전체 표시한다.
    pub(super) fn observation_picker(&self, scroll: &ScrollHandle, cx: &mut Context<CatalogView>) -> Stateful<Div>
    {
        let tab = self.tab_id;
        let search = &self.search;
        let mut panel = div().id(format!("catalog-observation-picker-{tab}")).flex().flex_col().gap_1().min_w_0();
        if !search.open
        {
            let open = control("catalog-material-open-search", "다른 관측 찾기", 38)
                .track_focus(&search.opener.focus)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                        && editor.tab_id == tab && !editor.search.open && view.decision.is_none()
                    {
                        editor.search.open = true;
                        editor.search.query.note.read(cx).focus.clone().focus(window, cx);
                        cx.notify();
                    }
                }));
            return panel.child(search.opener.track(scroll, open));
        }
        let submit = control("catalog-material-search", "관측 검색", 39).track_focus(&search.submit.focus)
            .on_click(cx.listener(move |view, _, window, cx| view.search_material_observations(tab, None, window, cx)));
        panel = panel.child(search.query.show(scroll)).child(search.submit.track(scroll, submit));
        let Some(page) = &search.page else
        {
            return panel;
        };
        let page_id = page.id;
        let mut results = div().id(format!("catalog-observations-{page_id}")).flex().flex_col().min_w_0().gap_1();
        if page.data["next_offset"].is_u64()
        {
            let next = control("catalog-material-next-observation", "다음 관측", 40).track_focus(&search.next.focus)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.search_material_observations(tab, Some(page_id), window, cx);
                }));
            results = results.child(search.next.track(scroll, next));
        }
        if page.data["returned_count"] == 0
        {
            results = results.child(label("catalog-material-search-empty", "일치하는 관측이 없습니다.".to_owned()));
        }
        let (_, short, observed, frequency, _) = FIELDS[self.active];
        let selected = self.properties[self.active].observation.as_ref().map(|detail| &detail["item"]["id"]);
        for (index, item) in page.data["items"].as_array().into_iter().flatten().take(LIMIT).enumerate()
        {
            let text = observation_label(item, short, observed, frequency);
            let target = &search.rows[index];
            let row = option("catalog-material-observation", index, text, selected == Some(&item["id"]), Role::Button)
                .track_focus(&target.focus).on_click(cx.listener(move |view, _, window, cx|
                {
                    view.choose_material_observation(page_id, index, window, cx);
                }));
            results = results.child(target.track(scroll, row));
        }
        panel.child(results)
    }
}

impl CatalogView
{
    /// @brief 다음 쪽은 해당 창에서 마지막으로 성공한 검색어와 결과 위치를 사용한다.
    fn search_material_observations(
        &mut self, tab: Uuid, next: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        let Some(ReviewEditor::Material(editor)) = &self.editor else
        {
            return;
        };
        if self.decision.is_some() || self.connection.editing || editor.tab_id != tab || !editor.search.open
        {
            return;
        }
        let (query, offset) = if let Some(id) = next
        {
            let Some(page) = editor.search.page.as_ref().filter(|page| page.id == id) else
            {
                return;
            };
            let Some(offset) = page.data["next_offset"].as_u64() else
            {
                return;
            };
            (page.query.clone(), offset)
        }
        else
        {
            (editor.search.query.note.read(cx).value().trim().to_owned(), 0)
        };
        if !self.committed(window, cx)
        {
            return;
        }
        let Some(ReviewEditor::Material(editor)) = &mut self.editor else
        {
            return;
        };
        let result = self.catalog.search(json!({"entity":"observations", "catalog_id":editor.catalog_id,
            "query":query, "offset":offset, "limit":LIMIT}));
        match result
        {
            Ok(page) =>
            {
                editor.search.page = Some(Page::new(query, page));
                self.failure = None;
            }
            Err(error) =>
            {
                editor.search.page = None;
                self.failure = Some(error.to_string());
            }
        }
        editor.search.submit.request();
        editor.search.submit.focus.focus(window, cx);
        cx.notify();
    }

    /// @brief 현재 조회의 행만 선택한다. 사용자가 관측값을 쓰기 전에는 물성의 미정 상태를 유지한다.
    fn choose_material_observation(&mut self, page: Uuid, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(ReviewEditor::Material(editor)) = &self.editor else
        {
            return;
        };
        let Some(record) = editor.search.page.as_ref().and_then(|current| current.record(page, index)) else
        {
            return;
        };
        let record = Value::String(record.to_owned());
        if self.decision.is_some() || self.connection.editing || !self.committed(window, cx)
        {
            return;
        }
        let Some(ReviewEditor::Material(editor)) = &mut self.editor else
        {
            return;
        };
        match observation_detail(&self.catalog, &editor.catalog_id, &record)
        {
            Ok(detail) =>
            {
                let property = &mut editor.properties[editor.active];
                let available = detail["item"][FIELDS[editor.active].2].is_number();
                if property.mode == Mode::Catalog && !available
                {
                    property.mode = Mode::Missing;
                }
                property.observation = Some(detail);
                editor.select_tab(editor.active);
                let target = if available { &editor.search.adopt } else { &editor.search.opener };
                target.request();
                target.focus.focus(window, cx);
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::Page;
    use serde_json::json;

    /// @brief 다른 제품 및 같은 제품 재검색에서 모두 지난 첫 행을 만료한다.
    #[test]
    fn only_the_current_observation_page_can_select_a_row()
    {
        let page = |id: &str| Page::new(id.to_owned(), json!({"items":[{"id":id}]}));
        let first = page("a");
        let changed = page("b");
        let repeat = page("b");
        assert_eq!(changed.record(first.id, 0), None);
        assert_eq!(repeat.record(changed.id, 0), None);
        assert_eq!(repeat.record(repeat.id, 0), Some("b"));
        assert_eq!(repeat.record(repeat.id, 1), None);
    }
}
