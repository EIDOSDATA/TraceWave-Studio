//! @brief 제조업체 자료의 키보드 탐색을 원문 조회 및 미적용 후보 전환과 분리한다.

use super::{CatalogView, Destination, TYPES, stack_caption};
use crate::list_navigation::next_index;
use crate::scroll_target::Target;
use gpui::{Context, Div, KeyDownEvent, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;

#[cfg(test)]
mod tests;

pub(super) const PAGE_LIMIT: usize = 8;

/// @brief 검색 조건과 무관하게 행과 페이지 단추의 탭 순서를 유지한다.
pub(super) struct RecordFocus
{
    rows: [Target; PAGE_LIMIT],
    pub(super) previous: Target,
    pub(super) next: Target,
}

impl RecordFocus
{
    /// @brief 목록 크기와 줄바꿈을 반영한 뒤 실제로 초점이 있는 단추만 드러낸다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let mut target = |index: usize|
        {
            let handle = cx.focus_handle().tab_index(9 + index as isize).tab_stop(true);
            Target::new(handle, window, cx)
        };
        Self
        {
            rows: std::array::from_fn(&mut target),
            previous: target(PAGE_LIMIT),
            next: target(PAGE_LIMIT),
        }
    }
}

/// @brief 이번 페이지에서 실제 원문 식별자가 있는 행만 이동 대상으로 삼는다.
fn destination(items: &[Value], index: usize, key: &str) -> Option<usize>
{
    let visible = items.iter().take(PAGE_LIMIT).enumerate().filter_map(|(position, item)|
    {
        item["id"].as_str().map(|_| position)
    }).collect::<Vec<_>>();
    let current = visible.iter().position(|&row| row == index)?;
    let next = next_index(current, visible.len(), key)?;
    Some(visible[next])
}

/// @brief 연결된 제조사 표를 읽는 중에도 해당 적층의 원래 행을 선택으로 표시한다.
fn selected(detail: &Value, kind: usize, id: &str) -> bool
{
    detail["item"]["id"] == id || (kind == 0 && detail["item"]["stackup_id"] == id)
}

impl CatalogView
{
    /// @brief 다른 페이지의 같은 순번으로 원문을 바꾸지 않고 조회가 끝난 행에 초점을 유지한다.
    pub(super) fn open_record(
        &mut self, id: &str, index: usize, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool
    {
        let Some(target) = self.record_focus.rows.get(index) else
        {
            return false;
        };
        if self.page.as_ref().and_then(|page| page["items"][index]["id"].as_str()) != Some(id)
        {
            return false;
        }
        let focus = target.focus.clone();
        self.show_original(id, 0, cx);
        if self.failure.is_some() || self.editor.is_some() ||
            self.source_data().and_then(|detail| detail["item"]["id"].as_str()) != Some(id)
        {
            return false;
        }
        self.record_focus.rows[index].request();
        focus.focus(window, cx);
        true
    }

    /// @brief 방향키는 원문을 열지 않고 Esc는 검색 조건과 현재 원문을 유지한다.
    fn navigate_record(&self, index: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if event.keystroke.modifiers.modified() || self.decision.is_some() || self.connection.editing
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape"
        {
            cx.stop_propagation();
            self.query.read(cx).focus.clone().focus(window, cx);
            return;
        }
        let Some(items) = self.page.as_ref().and_then(|page| page["items"].as_array()) else
        {
            return;
        };
        if let Some(next) = destination(items, index, key)
        {
            cx.stop_propagation();
            let target = &self.record_focus.rows[next];
            target.request();
            target.focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 조회한 원문은 체크 표시로, 키보드 초점은 밑줄과 테두리로 구분한다.
    pub(super) fn record_button(&self, index: usize, item: &Value, cx: &mut Context<Self>) -> Option<Div>
    {
        let id = item["id"].as_str()?.to_owned();
        let target = self.record_focus.rows.get(index)?;
        let name = item["stackup_label"].as_str().or_else(|| item[TYPES[self.kind].2].as_str()).unwrap_or(&id);
        let name = if self.kind == 0 || item["stackup_label"].is_string()
        {
            stack_caption::display(name)
        }
        else
        {
            name.to_owned()
        };
        let publisher = item["publisher"].as_str().unwrap_or("");
        let layers = item["layer_count"].as_u64().map(|value| format!(" · {value}층")).unwrap_or_default();
        let title = format!("{publisher} · {name}{layers}");
        let active = self.source_data().is_some_and(|detail| selected(detail, self.kind, &id));
        let caption = if active
        {
            format!("✓ {title}")
        }
        else
        {
            title.clone()
        };
        let page_id = self.page_id;
        let button = div().id(("catalog-record", index)).accessibility_id(format!("catalog-record-{index}"))
            .role(Role::Button).aria_label(title.clone()).track_focus(&target.focus)
            .focus(|style| style.underline().border_color(rgb(0x1464ce)))
            .border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
            .when(active, |row| row.bg(rgb(0xdceaf8)).aria_label(format!("선택됨 · {title}")))
            .cursor_pointer().px_2().py_1().text_size(gpui::rems(13. / 16.)).child(caption)
            .on_key_down(cx.listener(move |view, event, window, cx|
            {
                if view.page_id == page_id
                {
                    view.navigate_record(index, event, window, cx);
                }
            }))
            .on_click(cx.listener(move |view, _, window, cx|
            {
                if view.page_id == page_id
                {
                    view.request(Destination::Record(id.clone(), index), window, cx);
                }
            }));
        Some(target.track(&self.results, button).flex_none())
    }
}
