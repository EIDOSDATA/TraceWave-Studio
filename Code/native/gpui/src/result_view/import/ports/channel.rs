//! @brief 파일의 입력·출력 포트 축을 독립적으로 이동해 같은 검토 후보의 채널을 선택한다.

use super::super::{FocusTarget, Tab, Workspace, control, status};
use super::Draft;
use crate::result_view::workbench::command;
use gpui::{Context, Div, div, prelude::*};

/// @brief 포트 번호가 두 자리이면 S111처럼 모호해지는 이름을 행과 열로 구분한다.
pub(super) fn channel_name(kind: &str, [row, column]: [usize; 2], count: usize) -> String
{
    if count > 9
    {
        format!("{kind}[{},{}]", row + 1, column + 1)
    }
    else
    {
        format!("{kind}{}{}", row + 1, column + 1)
    }
}

/// @brief 선택한 축만 바꾸고 주파수 위치와 반대 축은 유지한다.
pub(super) fn advance(channel: [usize; 2], axis: usize, count: usize) -> Option<[usize; 2]>
{
    if axis > 1 || channel.iter().any(|index| *index >= count)
    {
        return None;
    }
    let mut next = channel;
    next[axis] = (next[axis] + 1) % count;
    Some(next)
}

impl Draft
{
    /// @brief 후보의 실제 포트 수에 맞춰 표본 표와 회로망 종류에 같은 제목을 사용한다.
    pub(in crate::result_view::import) fn channel_name(&self) -> String
    {
        let kind = self.review["descriptor"]["parameter_kind"].as_str().unwrap_or_default();
        channel_name(kind, self.channel, self.port_count())
    }

    /// @brief 두 포트 이상이면 방향을 명시하고 검토 표본의 행 또는 열을 바꾸는 조작을 제공한다.
    pub(in crate::result_view::import) fn channel_controls(
        &self, focus: &[FocusTarget; 2], cx: &mut Context<Workspace>,
    ) -> Div
    {
        let count = self.port_count();
        if count < 2
        {
            return div();
        }
        let [row, column] = self.channel;
        let token = self.command;
        let total = count * count;
        let text = format!("{} · 입력 P{} → 출력 P{} · 전체 {total}채널", self.channel_name(), column + 1, row + 1);
        let mut buttons = div().flex().flex_wrap().gap_2();
        for (axis, id, label) in [(0, "import-channel-output", "다음 출력 포트"), (1, "import-channel-input", "다음 입력 포트")]
        {
            buttons = buttons.child(focus[axis].track(command(control(id, label, 48), cx, move |view, _|
            {
                let import = &mut view.import;
                if view.tab != Tab::Import || import.port_editor.is_some() || import.csv_editor.is_some()
                    || import.pending.is_some()
                {
                    return None;
                }
                let draft = import.draft.as_mut().filter(|draft| draft.command == token)?;
                draft.channel = advance(draft.channel, axis, count)?;
                draft.limit_sample_column();
                Some(import.channel_focus[axis].handle())
            })));
        }
        div().flex().flex_col().gap_1().child(status("import-channel-direction", text)).child(buttons)
    }
}
