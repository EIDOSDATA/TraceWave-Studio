//! @brief 창별 메모의 한글 조합, 선택과 AccessKit 입력 경계를 처리한다.

use crate::preferences::InputFrame;
use gpui::{
    AccessibleAction, App, Bounds, ClipboardItem, Context, Element, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, GlobalElementId, InspectorElementId, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, Pixels, Point, ShapedLine, SharedString, Style, TextRun,
    UTF16Selection, UnderlineStyle, Window, accesskit::ActionData, div, fill, point, prelude::*,
    px, relative, rgb, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// @brief 한글 조합을 취소할 때 복원할 원문과 선택 방향을 보관한다.
struct Composition
{
    range: Range<usize>,
    original: String,
    anchor: usize,
    caret: usize,
}

#[derive(Default)]
struct Text
{
    content: String,
    anchor: usize,
    caret: usize,
    composition: Option<Composition>,
}

impl Text
{
    fn marked_range(&self) -> Option<Range<usize>>
    {
        self.composition.as_ref().map(|composition| composition.range.clone())
    }

    fn selection(&self) -> Range<usize>
    {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn utf16(&self, byte: usize) -> usize
    {
        self.content[..byte].encode_utf16().count()
    }

    fn byte(&self, offset: usize) -> usize
    {
        let mut utf16 = 0;
        for (byte, scalar) in self.content.char_indices()
        {
            utf16 += scalar.len_utf16();
            if offset < utf16
            {
                return byte;
            }
        }
        self.content.len()
    }

    fn to_utf16(&self, range: Range<usize>) -> Range<usize>
    {
        self.utf16(range.start)..self.utf16(range.end)
    }

    fn to_bytes(&self, range: Range<usize>) -> Range<usize>
    {
        self.byte(range.start)..self.byte(range.end.max(range.start))
    }

    /// @brief UTF-16 범위를 문서 위치로 해석하고 조합 내부 선택을 삽입점에 맞춘다.
    fn replace(&mut self, range: Option<Range<usize>>, input: &str, composing: bool, selected: Option<Range<usize>>)
    {
        // @brief 조합 전이나 취소 직후에 다시 온 빈 IME 알림에는 지울 대상이 없다.
        if input.is_empty() && range.is_none() && self.composition.is_none()
        {
            return;
        }
        let cancel_allowed = composing || range.is_none();
        let range = range.map(|range| self.to_bytes(range))
            .or_else(|| self.marked_range())
            .unwrap_or_else(|| self.selection());
        let text = input.replace(['\r', '\n'], " ");
        let current = self.composition.take().filter(|current| current.range == range);
        let end = range.start + text.len();

        if text.is_empty()
        {
            if cancel_allowed && let Some(current) = current
            {
                self.content.replace_range(range, &current.original);
                self.anchor = current.anchor;
                self.caret = current.caret;
                return;
            }
        }
        else if composing
        {
            let mut composition = current.unwrap_or_else(|| Composition {
                range: range.clone(),
                original: self.content[range.clone()].to_owned(),
                anchor: self.anchor,
                caret: self.caret,
            });
            composition.range = range.start..end;
            self.composition = Some(composition);
        }
        self.content.replace_range(range.clone(), &text);
        self.caret = end;
        self.anchor = end;
        if let Some(selected) = selected
        {
            let position = self.utf16(range.start);
            let units = text.encode_utf16().count();
            self.anchor = self.byte(position + selected.start.min(units));
            self.caret = self.byte(position + selected.end.min(units));
        }
    }

    fn boundary(&self, forwards: bool) -> usize
    {
        let indices = self.content.grapheme_indices(true);
        if forwards
        {
            indices.map(|(index, _)| index).find(|index| *index > self.caret)
                .unwrap_or(self.content.len())
        }
        else
        {
            indices.rev().map(|(index, _)| index).find(|index| *index < self.caret)
                .unwrap_or(0)
        }
    }
}

/// @brief 독립 메모 입력을 그리며 현재 창의 IME와 연결한다.
pub struct Note
{
    pub focus: FocusHandle,
    id: SharedString,
    name: SharedString,
    in_header: bool,
    text: Text,
    layout: Option<(ShapedLine, Point<Pixels>)>,
}

impl Note
{
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, cx: &App) -> Self
    {
        Self {
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            id: id.into(),
            name: name.into(),
            in_header: false,
            text: Text::default(),
            layout: None,
        }
    }

    /// @brief 프로젝트를 열 때 본창 메모의 내용·선택과 입력 초점을 유지하고 배치만 변경한다.
    pub(crate) fn dock_in_header(&mut self, cx: &mut Context<Self>)
    {
        self.in_header = true;
        self.layout = None;
        cx.notify();
    }

    /// @brief 이전 검토에서 보관한 값을 입력란의 초기 내용으로 보여준다.
    pub(crate) fn with_value(mut self, value: String) -> Self
    {
        self.text.replace(None, &value, false, None);
        self
    }

    /// @brief 조합 중인 문자열은 건드리지 않고 확정된 입력만 전체 선택한다.
    fn select_committed(&mut self)
    {
        if self.text.composition.is_none()
        {
            self.text.anchor = 0;
            self.text.caret = self.text.content.len();
        }
    }

    /// @brief 새 이름을 입력할 수 있도록 초기 내용 전체를 선택한다.
    pub(crate) fn select_initial_value(mut self) -> Self
    {
        self.select_committed();
        self
    }

    /// @brief 검토에서 거절한 수치를 키보드로 바로 교체할 수 있게 선택 범위를 알린다.
    pub(crate) fn select_for_correction(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.select_committed();
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// @brief 이 입력을 둘러싼 작업 흐름에 따라 창 안의 탭 순서를 지정한다.
    pub(crate) fn with_tab_index(mut self, index: isize) -> Self
    {
        self.focus = self.focus.tab_index(index);
        self
    }

    /// @brief 편집 모드가 바뀌면 입력과 선택을 유지한 채 표시 제목과 접근성 이름을 함께 바꾼다.
    pub(crate) fn set_label(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>)
    {
        self.name = name.into();
        cx.notify();
    }

    /// @brief 명령을 호출한 입력과 일치할 때만 원래 단위가 포함된 접근성 이름을 돌려준다.
    pub(crate) fn origin_label(&self, focus: &FocusHandle) -> Option<SharedString>
    {
        (focus == &self.focus).then(|| self.name.clone())
    }

    /// @brief Windows IME 조합을 포함한 현재 표시 입력을 읽는다.
    pub(crate) fn value(&self) -> &str
    {
        &self.text.content
    }

    /// @brief 검토 명령에는 조합이 끝난 입력만 넘긴다.
    pub(crate) fn committed_value(&self) -> Option<&str>
    {
        self.text.composition.is_none().then_some(self.value())
    }

    /// @brief 확정한 저장 설정으로 입력값과 커서를 바꾼다.
    pub(crate) fn replace_value(&mut self, value: &str, cx: &mut Context<Self>)
    {
        self.text = Text::default();
        self.text.replace(None,value,false,None);
        self.layout = None;
        cx.notify();
    }

    fn clicked(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        self.focus.focus(window, cx);
        if self.text.composition.is_none()
        {
            // @brief 다음 그리기 전에 글이 바뀌면 이전 줄의 바이트 위치를 쓰지 않는다.
            if let Some((line, origin)) = &self.layout
                && line.text.as_ref() == self.text.content
            {
                let offset = line.closest_index_for_x(event.position.x - origin.x);
                self.text.caret = offset;
                if !event.modifiers.shift
                {
                    self.text.anchor = offset;
                }
                window.notify_text_selection_changed(&self.focus);
            }
        }
        cx.notify();
    }

    /// @brief 키보드 편집은 빈 조합 알림과 구분하도록 선택한 UTF-16 범위를 명시한다.
    fn replace_selection(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>)
    {
        let range = self.text.to_utf16(self.text.selection());
        self.replace_text_in_range(Some(range), value, window, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        if self.text.composition.is_some()
        {
            // @brief 조합 중의 편집 키는 Windows IME가 처리한다.
            let shortcuts = crate::preferences::current(cx).shortcuts;
            use crate::preferences::ShortcutCommand::{Palette, Region, Rename};
            if [Palette, Region, Rename].into_iter().any(|command| command.matches(shortcuts, stroke))
            {
                cx.stop_propagation();
            }
            return;
        }
        let selection = self.text.selection();
        if stroke.modifiers.control && !stroke.modifiers.alt
        {
            match key
            {
                "a" =>
                {
                    self.select_committed();
                }
                "c" | "x" =>
                {
                    if !selection.is_empty()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.text.content[selection].to_owned()));
                        if key == "x"
                        {
                            self.replace_selection("", window, cx);
                        }
                    }
                }
                "v" =>
                {
                    if let Some(text) = cx.read_from_clipboard().and_then(|clipboard| clipboard.text())
                    {
                        self.replace_selection(&text, window, cx);
                    }
                }
                _ => return,
            }
        }
        else
        {
            match key
            {
                "backspace" | "delete" =>
                {
                    if selection.is_empty()
                    {
                        self.text.anchor = self.text.boundary(key == "delete");
                    }
                    self.replace_selection("", window, cx);
                }
                "left" | "right" | "home" | "end" =>
                {
                    let next = match key
                    {
                        "home" => 0,
                        "end" => self.text.content.len(),
                        "left" if !stroke.modifiers.shift && !selection.is_empty() => selection.start,
                        "right" if !stroke.modifiers.shift && !selection.is_empty() => selection.end,
                        _ => self.text.boundary(key == "right"),
                    };
                    self.text.caret = next;
                    if !stroke.modifiers.shift
                    {
                        self.text.anchor = next;
                    }
                }
                _ => return,
            }
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
        cx.stop_propagation();
    }
}

impl EntityInputHandler for Note
{
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String>
    {
        let bytes = self.text.to_bytes(range);
        *adjusted = Some(self.text.to_utf16(bytes.clone()));
        Some(self.text.content[bytes].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection>
    {
        Some(UTF16Selection {
            range: self.text.to_utf16(self.text.selection()),
            reversed: self.text.caret < self.text.anchor,
        })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        let range = self.text.to_bytes(range);
        self.text.anchor = range.start;
        self.text.caret = range.end;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize>
    {
        Some(self.text.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>>
    {
        self.text.marked_range().map(|range| self.text.to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.text.composition = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>)
    {
        self.text.replace(range, text, false, None);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>,
        window: &mut Window, cx: &mut Context<Self>,
    )
    {
        self.text.replace(range, text, true, selected);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>>
    {
        let (line, origin) = self.layout.as_ref()?;
        if line.text.as_ref() != self.text.content
        {
            return None;
        }
        let range = self.text.to_bytes(range);
        let x = |index| {
            (origin.x + line.x_for_index(index)).clamp(bounds.left(), bounds.right())
        };
        let start = x(range.start);
        let end = x(range.end);
        Some(Bounds::from_corners(
            point(start.min(end), bounds.top()),
            point(start.max(end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(&mut self, position: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize>
    {
        let (line, origin) = self.layout.as_ref()?;
        Some(self.text.utf16(line.closest_index_for_x(position.x - origin.x)))
    }
}

impl Render for Note
{
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        let entity = cx.entity();
        let preferences = crate::preferences::current(cx);
        let colors = crate::preferences::system_colors(preferences);
        let idle = InputFrame::new(self.in_header, false, preferences, colors);
        let active = InputFrame::new(self.in_header, true, preferences, colors);
        div().w_full().flex().gap(px(7.))
            .when(!self.in_header, |note| note.flex_col())
            .when(self.in_header, |note| note.min_w_0().items_center().text_size(gpui::rems(13. / 16.)))
            .when_some(colors, |note, colors| note.bg(rgb(colors.background)).text_color(rgb(colors.foreground)))
            .when(self.in_header, |note| note.child(div().flex_none().whitespace_nowrap().child(self.name.clone())))
            .when(!self.in_header, |note| note.child(self.name.clone()))
            .child(idle.apply(div().id(self.id.clone()))
                .accessibility_id(self.id.clone())
                .role(gpui::Role::TextInput)
                .aria_label(self.name.clone())
                .aria_value(self.text.content.clone())
                .track_focus(&self.focus)
                .focus(move |style| active.apply(style))
                .on_key_down(cx.listener(Self::key_down))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::clicked))
                .on_a11y_action(AccessibleAction::SetValue, move |data, window, cx|
                {
                    if let Some(ActionData::Value(text)) = data
                    {
                        entity.update(cx, |note, cx|
                        {
                            let end = note.text.content.encode_utf16().count();
                            note.replace_text_in_range(Some(0..end), text, window, cx);
                        });
                    }
                })
                .when(!self.in_header, |input| input.w_full().rounded(px(5.))
                    .text_size(gpui::rems(19. / 16.)).line_height(gpui::rems(27. / 16.)))
                .when(self.in_header, |input| input.min_w_0().flex_1().rounded(px(4.))
                    .text_size(gpui::rems(14. / 16.)).line_height(gpui::rems(20. / 16.)))
                .bg(rgb(colors.map_or(0xffffff, |colors| colors.background))).overflow_hidden()
                .child(NoteElement(cx.entity(), colors)))
    }
}

struct NoteElement(Entity<Note>, Option<crate::preferences::SystemColors>);

impl Element for NoteElement
{
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId>
    {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>>
    {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App)
        -> (LayoutId, Self::RequestLayoutState)
    {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App)
    {
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App)
    {
        let note = self.0.read(cx);
        let style = window.text_style();
        let text: SharedString = note.text.content.clone().into();
        let focus = note.focus.clone();
        let focused = focus.is_focused(window);
        let selection = note.text.selection();
        let selection_text = self.1.filter(|_| focused && !selection.is_empty())
            .map(|colors| rgb(colors.selection_text).into());
        let marked = note.text.marked_range();
        let mut cuts = vec![0, text.len()];
        if let Some(range) = &marked
        {
            cuts.extend([range.start, range.end]);
        }
        if selection_text.is_some()
        {
            cuts.extend([selection.start, selection.end]);
        }
        cuts.sort_unstable();
        let runs = cuts.windows(2).filter_map(|pair| {
            let start = pair[0];
            let end = pair[1];
            if start == end
            {
                return None;
            }
            let color = selection_text.filter(|_| selection.start <= start && end <= selection.end).unwrap_or(style.color);
            let underline = marked.as_ref().filter(|marked| marked.start <= start && end <= marked.end)
                .map(|_| UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false });
            Some(TextRun { len: end - start, color, font: style.font(), underline, background_color: None, strikethrough: None })
        }).collect::<Vec<_>>();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(text, font_size, &runs, None);
        let caret_x = line.x_for_index(note.text.caret);
        let shift = (caret_x - (bounds.size.width - px(2.))).max(px(0.));
        let origin = point(bounds.left() - shift, bounds.top());
        if focused
        {
            if selection.is_empty()
            {
                let caret = Bounds::new(point(origin.x + caret_x, origin.y), size(px(1.5), bounds.size.height));
                window.paint_quad(fill(caret, rgb(self.1.map_or(0x123857, |colors| colors.foreground))));
            }
            else
            {
                let left = origin.x + line.x_for_index(selection.start);
                let right = origin.x + line.x_for_index(selection.end);
                let selected = Bounds::new(point(left.min(right), origin.y), size((right - left).abs(), bounds.size.height));
                window.paint_quad(fill(selected, rgb(self.1.map_or(0xc3ddf5, |colors| colors.selection))));
            }
        }
        let _ = line.paint(origin, window.line_height(), gpui::TextAlign::Left, None, window, cx);
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        self.0.update(cx, |note, _| note.layout = Some((line, origin)));
    }
}

#[cfg(test)]
mod tests
{
    use super::Text;

    /// @brief 조합 전과 취소 직후의 빈 Windows 입력은 선택을 다시 지우지 않아야 한다.
    #[test]
    fn empty_input_before_or_after_composition_preserves_reverse_selection()
    {
        for marked in [true, false]
        {
            let mut text = Text::default();
            text.replace(None, "앞🙂나뒤", false, None);
            let range = text.to_bytes(1..4);
            text.anchor = range.end;
            text.caret = range.start;
            text.replace(None, "", marked, None);
            assert_eq!(text.content, "앞🙂나뒤");
            assert_eq!((text.anchor, text.caret), (range.end, range.start));
            text.replace(None, "ㅎ", true, Some(1..1));
            text.replace(None, "", !marked, None);
            text.replace(None, "", marked, None);
            assert_eq!(text.content, "앞🙂나뒤");
            assert_eq!((text.anchor, text.caret), (range.end, range.start));
            assert!(text.composition.is_none());
        }
    }

    /// @brief 조합이 없을 때도 명시적인 UTF-16 범위의 삭제와 전체 비우기는 동작한다.
    #[test]
    fn explicit_empty_replacement_deletes_only_the_requested_range()
    {
        let mut text = Text::default();
        text.replace(None, "앞🙂나뒤", false, None);
        text.replace(Some(1..4), "", false, None);
        assert_eq!(text.content, "앞뒤");
        assert_eq!(text.to_utf16(text.selection()), 1..1);
        text.replace(Some(0..2), "", false, None);
        assert!(text.content.is_empty());
        assert_eq!(text.selection(), 0..0);
    }

    #[test]
    fn composition_uses_utf16_and_keeps_surrounding_text()
    {
        let mut text = Text::default();
        text.replace(None, "🙂뒤", false, None);
        text.replace(Some(2..2), "ㅎ", true, Some(1..1));
        assert_eq!(text.content, "🙂ㅎ뒤");
        assert_eq!(text.to_utf16(text.marked_range().unwrap()), 2..3);
        text.replace(None, "한", true, Some(1..1));
        assert_eq!(text.utf16(text.caret), 3);
        text.replace(None, "", false, None);
        assert_eq!(text.content, "🙂뒤");
        text.replace(Some(2..2), "한", true, Some(1..1));
        text.replace(None, "韓", false, None);
        assert_eq!(text.content, "🙂韓뒤");
        assert!(text.composition.is_none());
        assert_eq!(text.selection(), 7..7);
    }

    #[test]
    fn cancelling_composition_restores_replaced_selection()
    {
        let mut text = Text::default();
        text.replace(None, "앞🙂나뒤", false, None);
        let original = text.to_bytes(1..4);
        text.anchor = original.end;
        text.caret = original.start;

        text.replace(None, "ㅎ", true, Some(1..1));
        text.replace(None, "한", true, Some(1..1));
        text.replace(None, "", true, None);
        assert_eq!(text.content, "앞🙂나뒤");
        assert_eq!(text.selection(), original);
        assert!(text.caret < text.anchor);
        assert!(text.composition.is_none());

        text.replace(None, "글", true, Some(1..1));
        text.replace(None, "", false, None);
        assert_eq!(text.content, "앞🙂나뒤");
        assert_eq!(text.selection(), original);
        assert!(text.caret < text.anchor);

        text.replace(None, "한", true, Some(1..1));
        text.replace(None, "韓", false, None);
        assert_eq!(text.content, "앞韓뒤");
        assert_eq!(text.selection(), 6..6);
        assert!(text.composition.is_none());
    }
}
