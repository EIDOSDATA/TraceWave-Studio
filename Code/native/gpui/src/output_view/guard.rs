//! @brief 좌표를 잃거나 이전 위치를 게시할 수 있는 출력 변경만 보류한다.

use super::*;

/// @brief 미반영 좌표가 있으면 원래 입력으로 돌아가고 기존 검토를 보존한다.
pub(super) fn drawing_change(
    cx: &mut Context<Workspace>,
    run: impl Fn(&mut OutputView, &mut Project, &mut App) -> Result<()> + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static
{
    cx.listener(move |workspace, _, window, cx|
    {
        let focus = workspace.edit_output(|view, project|
        {
            if let Some(handle) = view.pending_pin_focus(cx)
            {
                return Some(handle);
            }
            view.error = run(view, project, cx).err().map(|error| error.to_string());
            None
        }).flatten();
        if let Some(handle) = focus
        {
            handle.focus(window, cx);
        }
        cx.notify();
    })
}

impl OutputView
{
    /// @brief 검토 값을 사용하려는 지연 명령도 실행 시점의 편집 상태를 다시 확인한다.
    pub(super) fn require_pin_decision(&self, cx: &App) -> Result<()>
    {
        if self.pin_pending(cx)
        {
            return Err(Error::Conflict("기술 도면에서 입력한 좌표를 고정하거나 되돌리십시오."));
        }
        Ok(())
    }
}
