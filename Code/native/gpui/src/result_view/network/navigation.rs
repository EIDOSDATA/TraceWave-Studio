//! @brief 봉인한 네트워크의 채널·표시량과 실제 표본만 선택한다.

use super::{MODES, NetworkView, PAGE_SIZE, Workspace, array, status};
use crate::result_view::workbench::command;
use crate::workspace::control;
use gpui::{Context, Div, div, prelude::*};

/// @brief 두 자릿수 포트 번호의 행과 열을 구별하고 원본의 채널 식별자는 유지한다.
pub(super) fn channel_name(kind: &str, [row, column]: [usize; 2]) -> String
{
    if row >= 9 || column >= 9
    {
        return format!("{kind}({}, {})", row + 1, column + 1);
    }
    format!("{kind}{}{}", row + 1, column + 1)
}

/// @brief 임피던스와 어드미턴스에서는 산란 계수의 dB 모드를 건너뛴다.
pub(super) fn next_mode(mode: usize, scattering: bool) -> usize
{
    let first = usize::from(!scattering);
    let next = (mode.max(first) + 1) % MODES.len();
    next.max(first)
}

/// @brief 방향키는 보이는 페이지의 처음과 마지막 기록에서 멈추며 다른 단축키는 전달한다.
pub(in crate::result_view) fn marker_index(current: usize, count: usize, key: &str) -> Option<usize>
{
    let last = count.checked_sub(1)?;
    match key
    {
        "left" => Some(current.saturating_sub(1).min(last)),
        "right" => Some((current + 1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

impl NetworkView
{
    pub(super) fn move_marker(&mut self, key: &str) -> bool
    {
        let count = array(&self.page["samples"]).len();
        let Some(next) = marker_index(self.marker, count, key) else
        {
            return false;
        };
        self.marker = next;
        true
    }

    /// @brief 표시량을 바꿔도 채널과 고정한 주파수 목록을 유지한다.
    pub(super) fn channel_controls(
        &self, ports: String, count: usize, mode: String, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let mut row = div().flex().flex_wrap().items_center().gap_2()
            .child(status("network-channel", ports));
        if count > 1
        {
            let selectors = [("network-receiving-port", "다음 출력 포트"), ("network-driven-port", "다음 입력 포트")];
            for (axis, (id, title)) in selectors.into_iter().enumerate()
            {
                let button = control(id, title, 67 + axis as isize);
                row = row.child(self.controls[axis].track(command(button, cx, move |view, project|
                {
                    view.network.choose_port(project, &view.detail, axis, count);
                    Some(view.network.controls[axis].handle())
                })));
            }
        }
        let switch = command(control("network-view-next", "다음 표시량", 69), cx, |view, _|
        {
            let network = &mut view.network;
            network.mode = next_mode(network.mode, network.page["parameter_kind"] == "S");
            Some(network.controls[2].handle())
        });
        div().flex().flex_wrap().items_center().justify_between().gap_2()
            .child(row).child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("network-mode", mode)).child(self.controls[2].track(switch)))
    }

    /// @brief 페이지 경계에서 사라진 명령 대신 반대 방향으로 초점을 복원한다.
    pub(super) fn sample_controls(
        &self, offset: usize, next: Option<u64>, count: usize, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let mut row = div().flex().flex_wrap().gap_2().items_center();
        if offset > 0
        {
            let previous = command(control("network-page-prev", "이전 페이지", 70), cx, move |view, project|
            {
                view.network.read(project, &view.detail, offset.saturating_sub(PAGE_SIZE));
                let first = view.network.page["offset"] == 0;
                Some(view.network.controls[3 + usize::from(first)].handle())
            });
            row = row.child(self.controls[3].track(previous));
        }
        if let Some(next) = next
        {
            let forward = command(control("network-page-next", "다음 페이지", 71), cx, move |view, project|
            {
                view.network.read(project, &view.detail, next as usize);
                let more = view.network.page["next_offset"].is_number();
                Some(view.network.controls[3 + usize::from(more)].handle())
            });
            row = row.child(self.controls[4].track(forward));
        }
        if count > 1
        {
            let previous = command(control("network-sample-prev", "이전 기록", 72), cx, move |view, _|
            {
                view.network.marker = (view.network.marker + count - 1) % count;
                Some(view.network.controls[5].handle())
            });
            let forward = command(control("network-sample-next", "다음 기록", 73), cx, move |view, _|
            {
                view.network.marker = (view.network.marker + 1) % count;
                Some(view.network.controls[6].handle())
            });
            row = row.child(self.controls[5].track(previous)).child(self.controls[6].track(forward))
                .child(status("network-chart-keys", "차트에서 좌우 방향키로 기록 이동".to_owned()));
        }
        row
    }
}
