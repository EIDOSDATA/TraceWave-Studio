//! @brief 공용 속성 객체를 종류별로 찾아 같은 이름 입력을 연다.

use super::{KINDS, Workspace, control, label, object_kind, section_title};
use crate::workspace::{named_control, named_control_frame};
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, relative, rgb};
use serde_json::Value;
use uuid::Uuid;

const PAGE: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Selection
{
    kind: &'static str,
    id: Uuid,
}

impl Selection
{
    fn read(item: &Value) -> Option<Self>
    {
        let (kind, _) = object_kind(item["kind"].as_str()?)?;
        let id = Uuid::parse_str(item["id"].as_str()?).ok()?;
        Some(Self { kind, id })
    }
}

pub(in crate::workspace) struct NameList
{
    items: Vec<Value>,
    kind: Option<&'static str>,
    selected: Option<Selection>,
    offset: usize,
    group: FocusHandle,
    edit: FocusHandle,
    previous: FocusHandle,
    next: FocusHandle,
    row_focus: [FocusHandle; PAGE],
}

impl NameList
{
    fn new(items: Vec<Value>, cx: &mut Context<Workspace>) -> Self
    {
        Self { items, kind: None, selected: None, offset: 0,
            group: cx.focus_handle().tab_index(77).tab_stop(true),
            edit: cx.focus_handle().tab_index(78).tab_stop(true),
            previous: cx.focus_handle().tab_index(79).tab_stop(true),
            next: cx.focus_handle().tab_index(80).tab_stop(true),
            row_focus: std::array::from_fn(|index| cx.focus_handle().tab_index(81 + index as isize).tab_stop(true)) }
    }

    pub(in crate::workspace) fn refresh(&mut self, items: Vec<Value>)
    {
        self.items = items;
        let count = self.visible_items().count();
        self.offset = self.offset.min((count.saturating_sub(1) / PAGE) * PAGE);
        if !self.visible_items().any(|item| Selection::read(item) == self.selected)
        {
            self.selected = None;
        }
    }

    fn visible_items(&self) -> impl Iterator<Item = &Value>
    {
        self.items.iter().filter(|item| self.kind.is_none_or(|kind| item["kind"] == kind))
    }

    pub(in crate::workspace) fn render(&self, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let filtered = self.visible_items().collect::<Vec<_>>();
        let count = filtered.len();
        let end = (self.offset + PAGE).min(count);
        let filters = std::iter::once((None, ("all", "전체"))).chain(KINDS.into_iter()
            .filter(|(key, _)| self.items.iter().any(|item| item["kind"] == *key)).map(|(key, title)| (Some(key), (key, title))));
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(section_title("객체 이름"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("object-names-close", "닫기", 67)
                    .on_click(cx.listener(|view, _, window, cx| view.close_name_list(window, cx))))
                .children(filters.enumerate().map(|(index, (kind, (key, title)))| {
                    let selected = self.kind == kind;
                    named_control(format!("object-names-kind-{key}"), title, 68 + index as isize)
                        .role(Role::RadioButton).aria_selected(selected)
                        .when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(list) = &mut view.name_list
                            {
                                list.kind = kind;
                                list.offset = 0;
                                list.selected = None;
                                cx.notify();
                            }
                        }))
                })))
            .when_some(self.selected.filter(|_| clean), |panel, selection| {
                panel.child(control("object-names-edit", "이름 바꾸기", 78).track_focus(&self.edit)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(focus) = view.name_list.as_ref().map(|list| list.edit.clone())
                        {
                            view.open_object_name(selection.kind, Some(selection.id), focus, window, cx);
                        }
                    })))
            });
        if count == 0
        {
            return panel.child(label("object-names-empty", "표시할 객체가 없습니다.".to_owned()));
        }
        panel = panel.child(div().flex().flex_wrap().gap_2()
            .child(label("object-names-page", format!("{}~{end}번 · 총 {count}개", self.offset + 1)))
            .when(self.offset > 0, |row| row.child(control("object-names-previous", "이전 객체", 79).track_focus(&self.previous)
                .on_click(cx.listener(|view, _, window, cx| view.page_name_list(false, window, cx)))))
            .when(end < count, |row| row.child(control("object-names-next", "다음 객체", 80).track_focus(&self.next)
                .on_click(cx.listener(|view, _, window, cx| view.page_name_list(true, window, cx))))));
        panel.child(div().id("object-names-list").accessibility_id("object-names-list")
            .role(Role::Group).aria_label("종류와 표시 이름").track_focus(&self.group)
            .flex().flex_col().gap_1().p_1().border_1().border_color(rgb(0xd0d8e3))
            .child(div().flex().gap_2().px_2().py_1().bg(rgb(0xe8eff7))
                .child(div().w(relative(0.24)).child("종류")).child("표시 이름"))
            .children(filtered[self.offset..end].iter().enumerate().filter_map(|(index, item)| {
                let selection = Selection::read(item)?;
                let (_, kind_label) = object_kind(selection.kind)?;
                let name = item["label"].as_str()?.to_owned();
                let temporary = item["name_state"] == "temporary";
                let title = if temporary { format!("{kind_label} · {name} · 임시 표시") } else { format!("{kind_label} · {name}") };
                let selected = self.selected == Some(selection);
                let focus = self.row_focus[index].clone();
                Some(named_control_frame(format!("object-names-row-{}", selection.id), title, 81 + index as isize)
                    .track_focus(&self.row_focus[index]).aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .child(div().flex().gap_2().child(div().min_w_0().w(relative(0.24)).child(kind_label))
                        .child(div().flex_1().min_w_0().child(name)))
                    .on_click(cx.listener(move |view, _, _, cx| view.select_name_item(selection, cx)))
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                        if clean && crate::preferences::ShortcutCommand::Rename.matches(crate::preferences::current(cx).shortcuts, &event.keystroke)
                        {
                            view.select_name_item(selection, cx);
                            view.open_object_name(selection.kind, Some(selection.id), focus.clone(), window, cx);
                            cx.stop_propagation();
                        }
                    })))
            })))
    }
}

impl Workspace
{
    /// @brief 현재 개정의 편집 가능한 객체를 이름 목록으로 연다.
    pub(in crate::workspace) fn open_name_list(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.desktop_rename_items(self.project.head())
        {
            Ok(items) =>
            {
                if let Some(list) = &mut self.name_list
                {
                    list.refresh(items);
                }
                else
                {
                    self.name_list = Some(NameList::new(items, cx));
                }
                if let Some(list) = &self.name_list
                {
                    list.group.focus(window, cx);
                }
                self.port_view = None;
                self.compact_design.edit_properties();
                self.scroll.set_offset(Default::default());
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn close_name_list(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.name_list = None;
        if let Some(focus) = &self.name_list_focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn select_name_item(&mut self, selection: Selection, cx: &mut Context<Self>)
    {
        if let Some(list) = &mut self.name_list
        {
            list.selected = Some(selection);
            cx.notify();
        }
    }

    fn page_name_list(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(list) = &mut self.name_list
        {
            let count = list.visible_items().count();
            if forward && list.offset + PAGE < count
            {
                list.offset += PAGE;
            }
            if !forward
            {
                list.offset = list.offset.saturating_sub(PAGE);
            }
            list.selected = None;
            if list.offset == 0
            {
                list.next.focus(window, cx);
            }
            else if list.offset + PAGE >= count
            {
                list.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}
