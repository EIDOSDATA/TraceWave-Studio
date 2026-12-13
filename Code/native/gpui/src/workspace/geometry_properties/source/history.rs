//! @brief 실제 부모 개정에서 바뀐 도체를 골라 양쪽 개정과 출처를 읽기 전용으로 대조한다.

use super::{FocusTarget, Page, Workspace, control, label, rows, section_title, text};
use crate::workspace::named_control;
use gpui::{AccessibleAction, Context, Div, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeMap;

mod details;
mod list;
mod navigation;
mod values;

const EDGE: u32 = 0xd5deea;
const ACCENT: u32 = 0x1464ce;

pub(super) struct View
{
    pub(super) page: Value,
    pub(super) heading: FocusTarget,
    selected: usize,
    offset: usize,
    previous: Vec<usize>,
    choices: BTreeMap<usize, String>,
    entries: [FocusTarget; 12],
    pages: [FocusTarget; 2],
    detail: FocusTarget,
    back: FocusTarget,
}

impl View
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: Value::Null,
            heading: FocusTarget::new(54, window, cx),
            selected: 0,
            offset: 0,
            previous: Vec::new(),
            choices: BTreeMap::new(),
            entries: std::array::from_fn(|i| FocusTarget::new(55 + i as isize, window, cx)),
            pages: [67, 68].map(|order| FocusTarget::new(order, window, cx)),
            detail: FocusTarget::new(69, window, cx),
            back: FocusTarget::new(70, window, cx),
        }
    }

    pub(super) fn selected(&self) -> Option<&Value>
    {
        rows(&self.page["rows"]).get(self.selected)
    }

    /// @brief 개정 구간에 변경이 없더라도 이전 개정이 더 있는지 별도로 알린다.
    pub(super) fn render(&self, adoption: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let entries = rows(&self.page["rows"]);
        let range = values::range(&self.page);
        let heading = div().id("geometry-history-heading").accessibility_id("geometry-history-heading")
            .role(Role::Group).aria_label(format!("도체 변경 이력 · {range}"))
            .p_2().border_1().border_color(rgb(EDGE)).bg(rgb(0xf4f7fb))
            .focus(|style| style.border_color(rgb(ACCENT))).child(section_title("도체 변경 이력"))
            .child(label("geometry-history-range", range))
            .child(label("geometry-history-keys",
                "위아래 키로 변경 선택 · Enter로 상세 열기 · 좌우 키로 부모 구간 이동".to_owned()))
            .on_key_down(cx.listener(Workspace::history_key));
        let panel = div().flex().flex_col().gap_2()
            .child(self.heading.track_section(heading))
            .when_some(adoption["record_hash"].as_str(), |panel, hash|
            {
                panel.child(label("geometry-history-origin", format!("현재 보존 중인 최초 출처 채택 기록 {hash}")))
            })
            .when_some(self.page["boundary_revision_id"].as_str(), |panel, revision|
            {
                panel.child(label("geometry-history-unavailable", format!("보존 파일이 필요한 부모 개정 {revision}")))
            })
            .child(self.page_actions(cx));
        if self.page.is_null()
        {
            return panel;
        }
        panel.when(entries.is_empty(), |panel|
            {
                panel.child(label("geometry-history-empty", "이 페이지에 도체가 바뀐 개정이 없습니다.".to_owned()))
            })
            .when(!entries.is_empty(), |panel| panel.child(self.table(cx)))
            .when_some(self.selected(), |panel, change| panel.child(self.details(change, cx)))
            .child(label("geometry-history-policy",
                "읽기 전용 · 이력 조회로 명령을 다시 실행하지 않습니다. 과거 실행은 각 입력 개정을 유지합니다.".to_owned())
                .p_2().bg(rgb(0xeaf3ff)))
    }
}
