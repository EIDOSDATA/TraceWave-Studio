//! @brief 등간격 수와 명시 표본 초안을 한 번의 Rust 목표 편집으로 전달한다.

use super::{Workspace, control, field, label, named_control, rows, section_title};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

mod review;

const EDIT_PAGE_ROWS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind
{
    Linear,
    Explicit,
}

impl Kind
{
    fn key(self) -> &'static str
    {
        match self
        {
            Self::Linear => "linear",
            Self::Explicit => "explicit",
        }
    }
}

pub(super) struct SampleDraft
{
    initial_kind: String,
    kind: Kind,
    initial_count: String,
    initial_lines: Vec<String>,
    count: Entity<Note>,
    entry: Entity<Note>,
    lines: Vec<String>,
    selected: Option<usize>,
    offset: usize,
    maximum: usize,
    kinds: [FocusHandle; 2],
    previous: FocusHandle,
    next: FocusHandle,
    add: FocusHandle,
    scroll: gpui::ScrollHandle,
    count_anchor: ScrollAnchor,
    entry_anchor: ScrollAnchor,
    _scroll_focus: [Subscription; 2],
}

impl SampleDraft
{
    /// @brief 표본 수와 선택한 행의 입력란에 각각 초점 복귀용 스크롤 위치를 연결한다.
    pub(super) fn new(
        fields: &Value, maximum: usize, scroll: gpui::ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        let initial_kind = field(fields, "sampling.kind").as_str().unwrap_or_default().to_owned();
        let kind = if initial_kind == Kind::Explicit.key() { Kind::Explicit } else { Kind::Linear };
        let initial_count = field(fields, "sampling.count").as_str().unwrap_or_default().to_owned();
        let initial_lines = rows(field(fields, "sampling.explicit")).iter()
            .filter_map(|line| line.as_str().map(str::to_owned)).collect::<Vec<_>>();
        let count = cx.new(|cx| Note::new("target-samples-count", "등간격 표본 수", cx)
            .with_tab_index(132).with_value(initial_count.clone()));
        let entry = cx.new(|cx| Note::new("target-samples-entry", "선택한 표본의 값과 단위", cx).with_tab_index(153));
        let count_anchor = ScrollAnchor::for_handle(scroll.clone());
        let entry_anchor = ScrollAnchor::for_handle(scroll.clone());
        let count_focus = count.read(cx).focus.clone();
        let entry_focus = entry.read(cx).focus.clone();
        let subscriptions = [
            scroll_focus(&count_focus, &count_anchor, window, cx),
            scroll_focus(&entry_focus, &entry_anchor, window, cx),
        ];
        Self
        {
            initial_kind, kind,
            count,
            entry,
            count_anchor,
            entry_anchor,
            _scroll_focus: subscriptions,
            initial_count,
            lines: initial_lines.clone(),
            initial_lines,
            selected: None, offset: 0, maximum,
            kinds: [
                cx.focus_handle().tab_index(130).tab_stop(true),
                cx.focus_handle().tab_index(131).tab_stop(true),
            ],
            previous: cx.focus_handle().tab_index(150).tab_stop(true),
            next: cx.focus_handle().tab_index(151).tab_stop(true),
            add: cx.focus_handle().tab_index(154).tab_stop(true),
            scroll,
        }
    }

    /// @brief 표본 수와 명시 표본의 진단을 현재 입력 방식에 맞춰 돌려준다.
    pub(super) fn diagnostic_focus(&self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        match self.kind
        {
            Kind::Linear if path == "sampling.count" => Some(self.count.read(cx).focus.clone()),
            Kind::Explicit if path == "sampling.explicit" && self.selected.is_some() =>
            {
                Some(self.entry.read(cx).focus.clone())
            }
            _ => None,
        }
    }

    pub(super) fn first_choice(&self) -> &FocusHandle
    {
        &self.kinds[0]
    }

    /// @brief 등간격 수와 선택한 명시 표본은 입력란으로, 방식만 바꿨으면 선택 단추로 돌아간다.
    pub(super) fn review_focus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        match self.kind
        {
            Kind::Linear =>
            {
                let count = self.count.read(cx);
                if count.committed_value().is_none_or(|value| value != self.initial_count)
                {
                    return count.focus.clone();
                }
                self.first_choice().clone()
            }
            Kind::Explicit if self.selected.is_some() => self.entry.read(cx).focus.clone(),
            Kind::Explicit => self.kinds[1].clone(),
        }
    }

    /// @brief 코어가 지목한 행을 열기 전에 현재 행의 입력을 공백까지 보존한다.
    pub(super) fn reveal_error(
        &mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        if self.kind != Kind::Explicit || index >= self.lines.len()
        {
            return None;
        }
        if self.selected != Some(index)
        {
            self.select(index, window, cx).ok()?;
        }
        Some(self.entry.read(cx).focus.clone())
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let index = usize::from(self.kind == Kind::Explicit);
        self.kinds[index].focus(window, cx);
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let chooser = div().id("target-sample-kind").accessibility_id("target-sample-kind")
            .role(Role::Group).aria_label("표본 방식").flex().flex_wrap().gap_2()
            .children([(Kind::Linear, "등간격"), (Kind::Explicit, "명시 표본")].into_iter()
                .enumerate().map(|(index, (kind, title))| {
                    let selected = kind == self.kind;
                    control(match kind
                    {
                        Kind::Linear => "target-sample-linear",
                        Kind::Explicit => "target-sample-explicit",
                    }, title, 130 + index as isize).track_focus(&self.kinds[index])
                        .role(Role::RadioButton).aria_selected(selected)
                        .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                        .when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, window, cx|
                        {
                            view.change_samples(|samples, cx| samples.set_kind(kind, window, cx), cx)
                        }))
                }));
        let panel = div().flex().flex_col().gap_2().child(section_title("주파수 표본 초안")).child(chooser);
        match self.kind
        {
            Kind::Linear => panel.child(div().id("target-samples-count-anchor")
                .anchor_scroll(Some(self.count_anchor.clone())).child(self.count.clone())).child(label("target-samples-count-help",
                format!("대역 양끝을 포함해 2~{}개를 입력하십시오.", self.maximum))),
            Kind::Explicit => panel.child(self.render_explicit(cx)),
        }
    }

    fn render_explicit(&self, cx: &mut Context<Workspace>) -> Div
    {
        let end = (self.offset + EDIT_PAGE_ROWS).min(self.lines.len());
        let first = if end == 0 { 0 } else { self.offset + 1 };
        let list = div().id("target-samples-list").accessibility_id("target-samples-list")
            .role(Role::Group).aria_label("명시 표본 초안").flex().flex_wrap().gap_1()
            .children(self.lines.iter().enumerate().skip(self.offset).take(EDIT_PAGE_ROWS).map(|(index, value)| {
                let selected = self.selected == Some(index);
                let title = if selected { "편집 중" } else if value.is_empty() { "미입력" } else { value };
                named_control(format!("target-samples-row-{index}"), format!("{} · {title}", index + 1),
                    140 + (index - self.offset) as isize).aria_selected(selected)
                    .when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| view.change_samples(|samples, cx| {
                        samples.select(index, window, cx)
                    }, cx)))
            }));
        let actions = div().flex().flex_wrap().gap_2()
            .when(self.lines.len() < self.maximum, |row| row.child(control("target-samples-add", "표본 추가", 154)
                .track_focus(&self.add)
                .on_click(cx.listener(|view, _, window, cx| view.change_samples(|samples, cx| samples.add(window, cx), cx)))))
            .when(self.selected.is_some(), |row| row.child(control("target-samples-delete", "선택한 표본 삭제", 155)
                .on_click(cx.listener(|view, _, window, cx| view.change_samples(|samples, cx| samples.delete(window, cx), cx)))));
        div().w_full().flex().flex_col().gap_2()
            .child(label("target-samples-summary", format!("명시 표본 {first}~{end}번 · 총 {}개", self.lines.len())))
            .child(list)
            .child(div().flex().gap_2()
                .when(self.offset > 0, |row| row.child(control("target-samples-previous", "이전 표본", 150)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.change_samples(|samples, cx| samples.page(true, window, cx), cx)))))
                .when(end < self.lines.len(), |row| row.child(control("target-samples-next", "다음 표본", 151)
                    .track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.change_samples(|samples, cx| samples.page(false, window, cx), cx))))))
            .when_some(self.selected, |panel, index| panel.child(div().id("target-samples-entry-anchor")
                .anchor_scroll(Some(self.entry_anchor.clone())).flex().flex_col().gap_2()
                .child(label("target-samples-selection", format!("{}번 표본 편집", index + 1)))
                .child(self.entry.clone())))
            .child(actions)
            .child(label("target-samples-explicit-help",
                "대역 안에서 중복 없이 오름차순으로 입력하십시오. 표본 예시는 2400 MHz입니다.".to_owned()))
    }

    /// @brief 행을 옮길 때는 한글 조합이 끝났는지만 검사하고 숫자와 단위의 공백을 유지한다.
    fn committed_input<'a>(input: &'a Entity<Note>, cx: &'a Context<Workspace>) -> Result<&'a str>
    {
        input.read(cx).committed_value()
            .ok_or(Error::Schema("입력 조합을 마친 뒤 표본을 변경하십시오."))
    }

    fn store_selection(&mut self, cx: &Context<Workspace>) -> Result<()>
    {
        if let Some(index) = self.selected
        {
            self.lines[index] = Self::committed_input(&self.entry, cx)?.to_owned();
        }
        Ok(())
    }

    /// @brief 입력 조합 중에는 표본 방식을 바꾸지 않고 조합 중인 입력란으로 돌아간다.
    fn set_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        let result = match self.kind
        {
            Kind::Linear => Self::committed_input(&self.count, cx).map(|_| ()),
            Kind::Explicit => self.store_selection(cx),
        };
        if let Err(error) = result
        {
            self.review_focus(cx).focus(window, cx);
            return Err(error);
        }
        self.kind = kind;
        Ok(())
    }

    fn edit_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.offset = review::page_start(index);
        self.selected = Some(index);
        self.entry.update(cx, |entry, cx| entry.replace_value(&self.lines[index], cx));
        self.scroll.scroll_to_bottom();
        self.entry.read(cx).focus.clone().focus(window, cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        self.store_selection(cx)?;
        self.edit_row(index, window, cx);
        Ok(())
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        if self.lines.len() < self.maximum
        {
            self.store_selection(cx)?;
            let index = self.lines.len();
            self.lines.push(String::new());
            self.edit_row(index, window, cx);
        }
        Ok(())
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        if let Some(index) = self.selected
        {
            Self::committed_input(&self.entry, cx)?;
            self.lines.remove(index);
            self.selected = None;
            self.offset = self.offset.min(self.last_offset());
            self.scroll.scroll_to_bottom();
            self.add.focus(window, cx);
        }
        Ok(())
    }

    fn last_offset(&self) -> usize
    {
        review::page_start(self.lines.len().saturating_sub(1))
    }

    fn page(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        self.store_selection(cx)?;
        self.selected = None;
        let last = self.last_offset();
        self.offset = if backwards { self.offset.saturating_sub(EDIT_PAGE_ROWS) } else { (self.offset + EDIT_PAGE_ROWS).min(last) };
        if self.offset == 0
        {
            self.next.focus(window, cx);
        }
        else if self.offset == last
        {
            self.previous.focus(window, cx);
        }
        Ok(())
    }

    /// @brief 표본 방식을 바꾸면 새 방식에서 쓰는 필드만 보내고 그 밖의 초안은 창에 유지한다.
    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let mut changes = Map::new();
        if self.kind.key() != self.initial_kind
        {
            changes.insert("sampling.kind".to_owned(), json!(self.kind.key()));
        }
        match self.kind
        {
            Kind::Linear =>
            {
                let count = Self::committed_input(&self.count, cx)?.trim();
                if count != self.initial_count
                {
                    changes.insert("sampling.count".to_owned(), json!(count));
                }
            }
            Kind::Explicit =>
            {
                let current = self.selected.map(|index|
                {
                    Self::committed_input(&self.entry, cx).map(|value| (index, value))
                }).transpose()?;
                let lines = review::submitted_lines(&self.lines, current);
                if lines != self.initial_lines
                {
                    changes.insert("sampling.explicit".to_owned(), json!(lines));
                }
            }
        }
        Ok(changes)
    }
}

impl Workspace
{
    fn change_samples(&mut self, action: impl FnOnce(&mut SampleDraft, &mut Context<Self>) -> Result<()>, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(samples) = band.draft.as_mut().and_then(super::BandDraft::samples_mut)
            {
                band.edit_error = action(samples, cx).err().map(|error| error.to_string());
                cx.notify();
            }
        }
    }
}
