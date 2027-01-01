//! @brief 행의 선택과 실행을 구별하고 실행 직전에 검사 대상과 개정을 재확인한다.

use super::*;

/// @brief 행의 행동 열과 Enter가 같은 우선순위로 대상을 정한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action
{
    Recheck,
    Input,
    Locate(Uuid),
    Choose,
    Detail,
}

impl Action
{
    /// @brief 실행 대상이 여러 개면 첫 도체를 임의로 열지 않는다.
    pub(super) fn resolve(current: bool, input: bool, mut targets: impl Iterator<Item = Uuid>) -> Self
    {
        if !current
        {
            return Self::Recheck;
        }
        if input
        {
            return Self::Input;
        }
        match (targets.next(), targets.next())
        {
            (Some(id), None) => Self::Locate(id),
            (Some(_), Some(_)) => Self::Choose,
            _ => Self::Detail,
        }
    }

    /// @brief 원래 동작을 화면과 접근성 이름에 동일하게 표시한다.
    pub(super) fn title(self) -> &'static str
    {
        match self
        {
            Self::Recheck => "재검사",
            Self::Input => "입력란 이동",
            Self::Locate(_) => "위치 이동",
            Self::Choose => "대상 선택",
            Self::Detail => "상세",
        }
    }
}

impl ProblemView
{
    /// @brief 검사 원본에 기록되고 현재 표시 중인 도체만 이동 대상으로 삼는다.
    pub(super) fn visible_targets<'a>(&'a self, row: &'a Value, drawing: &'a Drawing, visibility: &'a LayerVisibility)
        -> impl Iterator<Item = (Uuid, &'a str)> + 'a
    {
        self.inspection.report.iter().flat_map(move |report| conductors(row, report))
            .filter(move |(id, _)| drawing.has_entity(*id) && drawing.shows_entity(*id, visibility))
    }

    /// @brief 이미 다른 목적으로 바뀌거나 편집기가 열린 화면의 늦은 명령을 무시한다.
    pub(super) fn bind(
        &self, button: Stateful<Div>, owner: Option<usize>, cx: &mut Context<Workspace>,
        run: impl Fn(&mut Workspace, bool, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div>
    {
        let page = self.inspection.page;
        let selection = owner.map(|index| (index, self.inspection.selection));
        let activate = Rc::new(cx.listener(move |workspace, jump: &bool, window, cx|
        {
            if workspace.pane == Pane::Problems && !workspace.has_input_review()
                && workspace.problems.as_ref().is_some_and(|view|
                    view.rule_editor.is_none() && view.inspection.page == page
                    && selection.is_none_or(|(index, key)| view.selected == Some(index) && view.inspection.selection == key))
            {
                run(workspace, *jump, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |event: &ClickEvent, window, cx|
        {
            let jump = match event
            {
                ClickEvent::Keyboard(event) => event.button == KeyboardButton::Enter,
                ClickEvent::Mouse(event) => event.up.click_count == 2,
                _ => false,
            };
            click(&jump, window, cx);
        }).on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&true, window, cx))
    }
}

/// @brief 현재 쪽의 행에만 초점을 연결한다. 이미 바뀐 쪽의 전역 행 번호는 버린다.
pub(super) fn row_slot(index: usize, offset: usize, total: usize) -> Option<usize>
{
    index.checked_sub(offset).filter(|slot| *slot < PAGE_SIZE && index < total)
}

impl Workspace
{
    /// @brief 단일 클릭과 공백 키는 선택만, Enter와 두 번 클릭, 접근성 실행은 실제 위치를 연다.
    pub(super) fn select_problem(&mut self, index: usize, jump: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.problems.as_mut() else
        {
            return;
        };
        let Some(slot) = row_slot(index, view.offset, view.rows().len()) else
        {
            return;
        };
        let (Some(revision), Some(row)) = (view.inspection.revision(), view.rows().get(index)) else
        {
            return;
        };
        let input = view.inspection.inputs.get(index).and_then(Option::as_ref).cloned();
        let targets = view.visible_targets(row, &self.drawing, &self.visibility).map(|(id, _)| id);
        let action = Action::resolve(view.inspection.current(self.project.head()), input.is_some(), targets);
        let count = row["entity_ids"].as_array().map_or(0, Vec::len);
        while view.target_focus.len() < count
        {
            let order = 43 + view.target_focus.len() as isize;
            view.target_focus.push(FocusTarget::new(order, window, cx));
        }
        view.inspection.renew_selection();
        view.selected = Some(index);
        self.error = None;
        cx.notify();
        if !jump
        {
            // 선택으로 도체 위치 단추가 다음 줄에 생기면 같은 행도 새 배치에서 다시 측정한다.
            view.row_focus[slot].reveal_after_layout(&self.scroll);
            return;
        }
        match action
        {
            Action::Recheck => self.check_problems(window, cx),
            Action::Input =>
            {
                if let Some(input) = input
                {
                    self.open_problem_input(revision, &input, window, cx);
                }
            }
            Action::Locate(id) => self.locate_problem(revision, id, window, cx),
            Action::Choose => view.target_focus[0].focus(window, cx),
            Action::Detail => view.row_focus[slot].focus(window, cx),
        }
    }
}
