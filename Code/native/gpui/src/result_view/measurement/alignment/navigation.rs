//! @brief 정렬 순서를 바꿔도 편집값과 한글 조합, 이동한 항목의 초점을 유지한다.

use super::{App, Context, Draft, FocusHandle, Grid, Input, Window, Workspace, focus};

impl Draft
{
    fn inputs(&self) -> impl Iterator<Item = &Input>
    {
        [&self.name, &self.reason, &self.evidence, &self.frequencies, &self.start, &self.stop, &self.count, &self.gap]
            .into_iter().chain(self.references.iter())
    }

    pub(super) fn composing(&self, cx: &App) -> Option<FocusHandle>
    {
        self.inputs().find(|input| input.value(cx).is_err()).map(|input| input.handle(cx))
    }

    /// @brief 숨긴 주파수 종류와 임피던스 입력도 복귀하면 다시 편집할 값이다.
    fn changed(&self, cx: &App) -> bool
    {
        self.grid != Grid::Unchanged || self.renormalize || self.order.iter().copied().ne(0..self.order.len())
            || self.inputs().any(|field| field.value(cx).is_ok_and(|value| !value.is_empty()))
    }
}

fn update(
    workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>,
    operation: impl FnOnce(&mut Draft) -> FocusHandle,
)
{
    let next = workspace.update_results(|view, _|
    {
        let draft = view.measurement.alignment.draft.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        draft.review = None;
        view.measurement.notice = None;
        Some(operation(draft))
    }).flatten();
    focus(next, window, cx);
}

pub(super) fn toggle_reference(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    update(workspace, window, cx, |draft|
    {
        draft.renormalize = !draft.renormalize;
        draft.reference_focus.handle()
    });
}

pub(super) fn switch_grid(
    workspace: &mut Workspace, grid: Grid, index: usize, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    update(workspace, window, cx, |draft|
    {
        draft.grid = grid;
        draft.grid_focus[index].handle()
    });
}

/// @brief 이동한 항목에서 같은 방향의 버튼이 사라질 때 반대 방향을 선택한다.
fn next_direction(from: usize, to: usize, count: usize) -> usize
{
    usize::from(to == 0 || to > from && to + 1 < count)
}

pub(super) fn move_port(
    workspace: &mut Workspace, from: usize, to: usize, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    update(workspace, window, cx, |draft|
    {
        let direction = next_direction(from, to, draft.order.len());
        draft.order.swap(from, to);
        draft.port_focus[to][direction].handle()
    });
}

pub(super) fn move_operation(
    workspace: &mut Workspace, from: usize, to: usize, direction: usize,
    window: &mut Window, cx: &mut Context<Workspace>,
)
{
    update(workspace, window, cx, |draft|
    {
        let id = draft.operations[from].index();
        draft.operations.swap(from, to);
        draft.operation_controls[id][direction].focus.clone()
    });
}

pub(super) fn cancel(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _|
    {
        let draft = view.measurement.alignment.draft.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        if draft.changed(cx)
        {
            draft.confirmation.visible = true;
            return Some(draft.confirmation.keep.handle());
        }
        None
    }).flatten();
    if target.is_some()
    {
        focus(target, window, cx);
    }
    else
    {
        discard(workspace, window, cx);
    }
}

pub(super) fn keep(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _|
    {
        let draft = view.measurement.alignment.draft.as_mut()?;
        draft.confirmation.visible = false;
        Some(draft.confirmation.cancel.handle())
    }).flatten();
    focus(target, window, cx);
}

pub(super) fn discard(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _|
    {
        let measurement = &mut view.measurement;
        let draft = measurement.alignment.draft.take()?;
        measurement.notice = None;
        if draft.record.is_object() && draft.record == measurement.selection
        {
            return Some(measurement.navigation.align[1].handle());
        }
        if draft.record.is_null() && view.detail["source"].is_object() && view.detail["pin"].is_object()
        {
            return Some(measurement.navigation.align[0].handle());
        }
        measurement.entry_handle()
    }).flatten();
    focus(target, window, cx);
}

#[cfg(test)]
mod tests
{
    use super::next_direction;

    /// @brief 처음과 끝의 포트는 복귀 방향만 남고 중간에서는 누른 방향으로 계속 이동한다.
    #[test]
    fn port_focus_stays_with_the_moved_source()
    {
        assert_eq!(next_direction(0, 1, 2), 0);
        assert_eq!(next_direction(1, 0, 2), 1);
        assert_eq!(next_direction(0, 1, 3), 1);
        assert_eq!(next_direction(2, 1, 3), 0);
        assert_eq!(next_direction(1, 2, 3), 0);
    }
}
