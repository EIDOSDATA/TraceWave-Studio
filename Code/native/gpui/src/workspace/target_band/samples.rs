//! @brief 등간격 수와 명시 표본 초안을 한 번의 Rust 목표 편집으로 전달한다.

use super::{Workspace, control, edit::diagnostics::DraftAlert, field, label, rows, section_title};
use crate::{note::Note, workspace::{scroll_focus, scroll_focus_if}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

mod explicit;
mod navigation;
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
    pages_anchor: ScrollAnchor,
    _scroll_focus: [Subscription; 4],
}

impl SampleDraft
{
    /// @brief 표본 수와 선택한 행의 입력란, 쪽 이동 단추에 초점 복귀용 스크롤 위치를 연결한다.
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
        let pages_anchor = ScrollAnchor::for_handle(scroll.clone());
        let previous = cx.focus_handle().tab_index(150).tab_stop(true);
        let next = cx.focus_handle().tab_index(151).tab_stop(true);
        let count_focus = count.read(cx).focus.clone();
        let entry_focus = entry.read(cx).focus.clone();
        let subscriptions = [
            scroll_focus(&count_focus, &count_anchor, window, cx),
            scroll_focus(&entry_focus, &entry_anchor, window, cx),
            scroll_focus_if(&previous, &pages_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&next, &pages_anchor, Window::last_input_was_keyboard, window, cx),
        ];
        Self
        {
            initial_kind, kind,
            count,
            entry,
            count_anchor,
            entry_anchor,
            pages_anchor,
            _scroll_focus: subscriptions,
            initial_count,
            lines: initial_lines.clone(),
            initial_lines,
            selected: None, offset: 0, maximum,
            kinds: [
                cx.focus_handle().tab_index(130).tab_stop(true),
                cx.focus_handle().tab_index(131).tab_stop(true),
            ],
            previous,
            next,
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

    pub(super) fn render(&self, alert: &mut DraftAlert<'_>, cx: &mut Context<Workspace>) -> Div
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
                .anchor_scroll(Some(self.count_anchor.clone())).flex().flex_col().gap_2()
                .child(self.count.clone()).children(alert.take_for(&self.count.read(cx).focus)))
                .child(label("target-samples-count-help", format!("대역 양끝을 포함해 2~{}개를 입력하십시오.", self.maximum))),
            Kind::Explicit => panel.child(self.render_explicit(alert.take_for(&self.entry.read(cx).focus), cx)),
        }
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

    /// @brief 같은 입력란을 재사용해도 현재 행 번호와 내용, 삽입 위치를 함께 갱신한다.
    fn edit_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.offset = review::page_start(index);
        self.selected = Some(index);
        let focus = self.entry.update(cx, |entry, cx|
        {
            entry.set_label(format!("{}번 표본의 값과 단위", index + 1), cx);
            entry.replace_value(&self.lines[index], cx);
            entry.focus.clone()
        });
        if focus.is_focused(window)
        {
            self.entry_anchor.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
            window.notify_text_selection_changed(&focus);
        }
        else
        {
            self.scroll.scroll_to_bottom();
            focus.focus(window, cx);
        }
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        if self.kind != Kind::Explicit || index >= self.lines.len()
        {
            return Ok(());
        }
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

    /// @brief 같은 쪽 단추를 다시 눌러도 새 목록 아래에서 초점과 단추가 함께 보이게 한다.
    fn page(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        let Some((offset, use_previous)) = review::turn_page(self.offset, self.lines.len(), backwards) else
        {
            return Ok(());
        };
        self.store_selection(cx)?;
        self.selected = None;
        self.offset = offset;
        let focus = if use_previous { &self.previous } else { &self.next };
        focus.focus(window, cx);
        self.pages_anchor.scroll_to(window, cx);
        window.on_next_frame(|window, _| window.refresh());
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

/// @brief 선택한 행과 페이지는 진단의 근거가 아니다. 표본 방식이나 행 수가 바뀐 경우만 표본 진단을 해제한다.
fn retain_diagnostic(from_samples: bool, before: (Kind, usize), after: (Kind, usize)) -> bool
{
    !from_samples || before == after
}

impl Workspace
{
    fn change_samples(&mut self, action: impl FnOnce(&mut SampleDraft, &mut Context<Self>) -> Result<()>, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            let Some(draft) = &mut band.draft else
            {
                return;
            };
            let rejected = draft.rejected.clone();
            if let Some(samples) = draft.samples_mut()
            {
                let from_samples = rejected.as_ref().is_some_and(|focus|
                {
                    focus == &samples.entry.read(cx).focus || focus == &samples.count.read(cx).focus
                });
                let before = (samples.kind, samples.lines.len());
                if let Err(error) = action(samples, cx)
                {
                    draft.rejected = Some(samples.review_focus(cx));
                    band.edit_error = Some(error.to_string());
                }
                else if !retain_diagnostic(from_samples, before, (samples.kind, samples.lines.len()))
                {
                    draft.rejected = None;
                    band.edit_error = None;
                }
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{Kind, retain_diagnostic};

    /// @brief 표본 40개의 행과 쪽을 옮겨도 같은 오류를 유지하고 순번이 달라지면 다시 검토한다.
    #[test]
    fn row_and_page_changes_preserve_the_rejected_sample()
    {
        let original = (Kind::Explicit, 40);
        assert!(retain_diagnostic(true, original, (Kind::Explicit, 40)));
        assert!(!retain_diagnostic(true, original, (Kind::Explicit, 39)));
        assert!(!retain_diagnostic(true, original, (Kind::Explicit, 41)));
        assert!(!retain_diagnostic(true, original, (Kind::Linear, 40)));
        assert!(retain_diagnostic(false, original, (Kind::Linear, 40)));
    }
}
