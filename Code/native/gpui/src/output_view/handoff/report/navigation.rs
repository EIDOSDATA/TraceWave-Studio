//! @brief 보고서의 근거 이름과 같은 원문 줄 사이에서 하나의 키보드 위치를 공유한다.

use super::*;
use gpui::KeyDownEvent;

/// @brief 같은 이름의 발행과 재검수를 섞지 않도록 현재 검토, 페이지와 원문 줄로 대상을 고정한다.
#[derive(Clone)]
pub(super) struct Links
{
    location: Location,
    lines: Rc<[usize]>,
    cursor: Option<usize>,
}

impl Links
{
    /// @brief 현재 쪽에 기억한 행이 없으면 첫 근거부터 탐색한다.
    pub(super) fn new(form: &HandoffView, location: &Location, markdown: &str) -> Self
    {
        let lines = preview::evidence_lines(markdown, form.report_page);
        let cursor = form.report_line.filter(|line| lines.contains(line)).or_else(|| lines.first().copied());
        Self
        {
            location: location.clone(),
            lines: lines.into(),
            cursor,
        }
    }

    /// @brief 현재 페이지에서 실제로 오갈 수 있는 행에만 조작 방법을 표시한다.
    pub(super) fn hint(&self) -> Option<String>
    {
        self.cursor?;
        if self.location.source
        {
            Some("↑↓ 근거 이동 · Esc 표로 복귀".to_owned())
        }
        else
        {
            Some("↑↓ 근거 이동 · Enter 원문 보기".to_owned())
        }
    }

    /// @brief 근거 표에서 현재 이름을 포함한 행 전체를 스크롤 영역 안에 둔다.
    pub(super) fn row(&self, line: usize, row: Div, form: &HandoffView) -> Div
    {
        if self.cursor == Some(line)
        {
            return form.focus.entry.track_first_child(row, false);
        }
        row
    }

    /// @brief 키보드 정지점은 현재 이름 하나에만 주고 나머지 이름도 클릭할 수 있게 한다.
    pub(super) fn cell(
        &self, line: usize, column: usize, name: &str, cell: Stateful<Div>,
        form: &HandoffView, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        if !self.lines.contains(&line)
        {
            return cell;
        }
        let cell = cell.when(self.cursor == Some(line), |cell| cell.bg(rgb(0xe7f1ff)));
        if column != 1
        {
            return cell;
        }
        self.button(line, cell.aria_label(format!("{line}줄 원문 보기 · {name}")), form, cx)
    }

    /// @brief 제목, 빈 줄, 구분선, 해석 조건을 제외한 근거 줄만 표와 연결한다.
    pub(super) fn source(
        &self, line: usize, raw: &str, text: Stateful<Div>, form: &HandoffView, cx: &mut Context<Workspace>,
    ) -> Div
    {
        if !self.lines.contains(&line)
        {
            return div().min_w_0().child(text);
        }
        let button = self.button(line, text.aria_label(format!("{line}줄 표로 돌아가기 · {raw}")), form, cx);
        if self.cursor == Some(line)
        {
            return form.focus.source_line.track_input(button.bg(rgb(0xe7f1ff)));
        }
        div().min_w_0().child(button)
    }

    /// @brief 클릭, 접근성 실행과 Enter가 같은 줄 번호로 이동한다.
    fn button(
        &self, line: usize, cell: Stateful<Div>, form: &HandoffView, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let current = self.cursor == Some(line);
        let button = cell.role(Role::Button).cursor_pointer().text_color(rgb(0x105598))
            .border_l_2().pl_1().border_color(rgb(if current { 0x1464ce } else { 0xd5deea }))
            .hover(|style| style.bg(rgb(0xdbeafb)))
            .focus(|style| style.bg(rgb(0x154e87)).text_color(rgb(0xffffff)))
            .when(current, |button|
            {
                let links = self.clone();
                button.track_focus(&target(form).handle()).on_key_down(cx.listener(move |view, event, window, cx|
                {
                    links.key(view, event, window, cx);
                }))
            });
        self.location.bind(button, Action::Line(line), cx)
    }

    /// @brief 방향키는 현재 쪽에서만 이동하고 원문에서 Esc를 누르면 그 행으로 돌아간다.
    fn key(
        &self, workspace: &mut Workspace, event: &KeyDownEvent,
        window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift
        {
            return;
        }
        if workspace.visible_output().is_none()
        {
            return;
        }
        let scroll = workspace.scroll.clone();
        let handled = workspace.edit_output(|view, _|
        {
            if !self.location.matches(view) || !target(&view.handoff).handle().is_focused(window)
            {
                return None;
            }
            let line = view.handoff.report_line.filter(|line| self.lines.contains(line)).or(self.cursor)?;
            if self.location.source && key.key == "escape"
            {
                Action::Line(line).apply(&mut view.handoff)?.focus(window, cx);
                return Some(());
            }
            let next = destination(&self.lines, line, &key.key)?;
            view.handoff.report_line = Some(next);
            target(&view.handoff).reveal_after_layout(&scroll);
            Some(())
        });
        if handled.flatten().is_some()
        {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

/// @brief 보기마다 독립된 초점으로 전환 직후 새 배치에서 위치를 측정한다.
pub(super) fn target(form: &HandoffView) -> &FocusTarget
{
    if form.report_source
    {
        return &form.focus.source_line;
    }
    &form.focus.entry
}

/// @brief 실제로 표시한 원문 줄만 순회하고 페이지 양끝에서는 더 이동하지 않는다.
fn destination(lines: &[usize], line: usize, key: &str) -> Option<usize>
{
    let index = lines.iter().position(|number| *number == line)?;
    match key
    {
        "up" => lines.get(index.saturating_sub(1)),
        "down" => lines.get(index + 1).or_else(|| lines.last()),
        "home" => lines.first(),
        "end" => lines.last(),
        _ => None,
    }.copied()
}

#[cfg(test)]
mod tests
{
    use super::destination;

    /// @brief 이름이 같아도 각각의 줄로 이동하고 빈 쪽이나 근거 이외의 키는 건드리지 않는다.
    #[test]
    fn movement_stays_inside_report_entries()
    {
        let lines = [12, 18, 19, 21, 25];
        assert_eq!(destination(&lines, 18, "down"), Some(19));
        assert_eq!(destination(&lines, 21, "up"), Some(19));
        assert_eq!(destination(&lines, 12, "up"), Some(12));
        assert_eq!(destination(&lines, 25, "down"), Some(25));
        assert_eq!(destination(&lines, 19, "home"), Some(12));
        assert_eq!(destination(&lines, 19, "end"), Some(25));
        assert_eq!(destination(&lines, 20, "end"), None);
        assert_eq!(destination(&lines, 19, "tab"), None);
        assert_eq!(destination(&[], 12, "home"), None);
    }
}
