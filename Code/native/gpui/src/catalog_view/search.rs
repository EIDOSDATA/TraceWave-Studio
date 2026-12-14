//! @brief 검색 조건, 조회 개정과 실제 페이지 시작 위치를 분리하여 보존한다.

use super::{CatalogView, Destination, TYPES};
use crate::workspace::{control, label};
use gpui::{Context, Div, Role, SharedString, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};

const INVALID_LAYER_COUNT: &str = "층수는 1 이상의 정수로 입력해 주세요.";

/// @brief 코어에서 층수 기준을 제공하는 적층과 관측치에만 정수 필터를 사용한다.
fn supports_layers(kind: usize) -> bool
{
    matches!(TYPES[kind].0, "stackups" | "observations")
}

/// @brief 제조업체 표의 물리행 수를 도체 층수로 바꾸거나 원문 검색어를 바꾸지 않는다.
fn search_input(kind: usize, query: &str, publisher: &str, layers: &str) -> Result<Value, &'static str>
{
    let mut input = json!({"entity": TYPES[kind].0, "query": query.trim(), "limit": 8, "include_total": true});
    if !publisher.trim().is_empty()
    {
        input["filters"]["publisher"] = json!(publisher.trim());
    }
    if supports_layers(kind) && !layers.trim().is_empty()
    {
        let text = layers.trim();
        let count = text.strip_suffix('층').unwrap_or(text).trim().parse::<u32>().ok()
            .filter(|count| *count > 0).ok_or(INVALID_LAYER_COUNT)?;
        input["filters"]["layer_count"] = json!(count);
    }
    Ok(input)
}

/// @brief 응답 크기 제한으로 한 페이지가 검색 건수보다 짧아진 경우도 이전 위치를 정확히 찾는다.
fn update_offsets(previous: &mut Vec<u64>, current: u64, input: &Value)
{
    if let Some(offset) = input["offset"].as_u64()
    {
        if offset > current
        {
            previous.push(current);
        }
        else if previous.last() == Some(&offset)
        {
            previous.pop();
        }
    }
    else
    {
        previous.clear();
    }
}

impl CatalogView
{
    /// @brief 다른 자료 종류에서 돌아올 때도 잘못된 층수를 직접 고칠 수 있게 한다.
    pub(super) fn start_search(&mut self, kind: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        match search_input(kind, self.query.read(cx).value(), self.publisher.read(cx).value(), self.layers.read(cx).value())
        {
            Ok(input) => self.request(Destination::Search(kind, input), window, cx),
            Err(message) =>
            {
                self.failure = Some(message.to_owned());
                self.layers.read(cx).focus.clone().focus(window, cx);
                cx.notify();
            }
        }
    }

    /// @brief 새 결과를 정상적으로 읽은 경우에만 이전 원문과 확인한 후보를 교체한다.
    pub(super) fn show_page(&mut self, kind: usize, input: Value, cx: &mut Context<Self>)
    {
        match self.catalog.search(input.clone())
        {
            Ok(page) =>
            {
                let offset = self.page.as_ref().and_then(|page| page["offset"].as_u64()).unwrap_or(0);
                update_offsets(&mut self.previous, offset, &input);
                self.kind = kind;
                self.request = Some(input);
                self.page = Some(page);
                self.detail = None;
                self.draft = None;
                self.review = None;
                self.editor = None;
                self.applied = None;
                self.failure = None;
                self.scroll.set_offset(Default::default());
                self.results.set_offset(Default::default());
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }

    fn page_request(&self, offset: u64) -> Value
    {
        let mut input = self.request.clone().expect("검색 결과의 조건이 필요합니다.");
        input["catalog_id"] = self.page.as_ref().expect("현재 자료 개정이 필요합니다.")["catalog_id"].clone();
        input["offset"] = json!(offset);
        input
    }

    /// @brief 층수 필터가 없는 화면에서는 검색어와 업체에 폭을 나눠 준다.
    pub(super) fn search_fields(&self) -> Div
    {
        let layers = supports_layers(self.kind) || self.failure.as_deref() == Some(INVALID_LAYER_COUNT);
        let columns = if layers
        {
            3
        }
        else
        {
            2
        };
        div().w_full().grid().grid_cols(columns).gap_3()
            .child(self.publisher.clone()).child(self.query.clone())
            .when(layers, |fields| fields.child(self.layers.clone()))
    }

    /// @brief 검색 결과와 편집 본문에 독립 스크롤을 두고 선택한 자료를 표시한다.
    pub(super) fn records(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let mut rows = div().id("catalog-records").accessibility_id("catalog-records")
            .role(Role::Group).aria_label("검색한 제조업체 자료").flex().flex_col().gap_2().overflow_y_scroll()
            .track_scroll(&self.results).min_h_0().min_w_0();
        let Some(page) = &self.page else
        {
            return rows.child("자료 발행 업체와 소재 제조사는 다를 수 있습니다. 원문과 시험 조건을 확인해 주세요.");
        };
        let total = page["total_count"].as_u64().unwrap_or(0);
        let start = page["offset"].as_u64().unwrap_or(0);
        let count = page["returned_count"].as_u64().unwrap_or(0);
        let range = if count == 0
        {
            "조건을 바꾸고 다시 검색하세요.".to_owned()
        }
        else
        {
            format!("{}페이지 · {}~{}건", self.previous.len() + 1, start + 1, start + count)
        };
        rows = rows.child(div().flex().flex_wrap().gap_2()
            .child(label("catalog-count", format!("검색 결과 {total}건")))
            .child(label("catalog-range", range)));
        if let Some(request) = &self.request
        {
            let same_filters = search_input(self.kind, self.query.read(cx).value(), self.publisher.read(cx).value(),
                self.layers.read(cx).value()).is_ok_and(|input|
                {
                    input["filters"] == request["filters"] && input["query"] == request["query"]
                });
            if !same_filters
            {
                rows = rows.child(label("catalog-old-filters", "이전 검색 결과 · 새 조건은 검색을 눌러 반영하세요.".into())
                    .text_color(rgb(0x85400d)));
            }
        }
        for (index, item) in page["items"].as_array().into_iter().flatten().enumerate()
        {
            let Some(id) = item["id"].as_str().map(str::to_owned) else
            {
                continue;
            };
            let name = item["stackup_label"].as_str().or_else(|| item[TYPES[self.kind].2].as_str()).unwrap_or(&id);
            let publisher = item["publisher"].as_str().unwrap_or("");
            let layers = item["layer_count"].as_u64().map(|value| format!(" · {value}층")).unwrap_or_default();
            let title: SharedString = format!("{publisher} · {name}{layers}").into();
            let selected = self.detail.as_ref().is_some_and(|source|
            {
                source["item"]["id"] == id || (self.kind == 0 && source["item"]["stackup_id"] == id)
            });
            let caption = if selected
            {
                format!("✓ {title}")
            }
            else
            {
                title.to_string()
            };
            rows = rows.child(div().id(("catalog-record", index)).accessibility_id(format!("catalog-record-{index}"))
                .role(Role::Button).aria_label(title.clone()).tab_index(9 + index as isize)
                .focus(|style| style.border_color(rgb(0x1464ce)))
                .border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
                .when(selected, |row| row.bg(rgb(0xdceaf8)).aria_label(format!("선택됨 · {title}")))
                .cursor_pointer().px_2().py_1().text_size(px(13.)).child(caption)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.request(Destination::Original(id.clone(), 0), window, cx);
                })));
        }
        let mut actions = div().flex().flex_wrap().gap_1();
        for (offset, id, title) in [
            (self.previous.last().copied(), "catalog-previous", "이전 결과"),
            (page["next_offset"].as_u64(), "catalog-next", "다음 결과"),
        ]
        {
            if let Some(offset) = offset
            {
                let input = self.page_request(offset);
                actions = actions.child(control(id, title, 17)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.request(Destination::Search(view.kind, input.clone()), window, cx);
                    })));
            }
        }
        rows.child(actions)
    }
}

#[cfg(test)]
mod tests
{
    use super::{search_input, update_offsets};
    use serde_json::json;

    /// @brief 4층 자료 검색에서도 검색어와 업체는 쓰인 그대로 유지한다.
    #[test]
    fn layer_filter_only_accompanies_supported_kinds()
    {
        let list = search_input(0, " 4층 ", "JLCPCB", "4층").unwrap();
        assert_eq!(list["filters"], json!({"publisher": "JLCPCB", "layer_count": 4}));
        assert_eq!(list["query"], "4층");
        assert_eq!(search_input(1, "", "", " 4 ").unwrap()["filters"]["layer_count"], 4);
        assert!(search_input(4, "", "", "7").unwrap()["filters"].is_null());
        assert!(search_input(0, "", "", "0").is_err());
        assert!(search_input(0, "", "", "2.5").is_err());
    }

    /// @brief 응답 바이트 제한으로 건수가 달라지는 왕복과 새 검색을 확인한다.
    #[test]
    fn back_uses_exact_page_offsets_and_new_search_forgets_them()
    {
        let mut history = Vec::new();
        update_offsets(&mut history, 0, &json!({"offset": 5}));
        update_offsets(&mut history, 5, &json!({"offset": 13}));
        assert_eq!(history, [0, 5]);
        update_offsets(&mut history, 13, &json!({"offset": 5}));
        assert_eq!(history, [0]);
        update_offsets(&mut history, 5, &json!({}));
        assert!(history.is_empty());
    }
}
