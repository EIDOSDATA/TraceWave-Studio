//! @brief 인계 단추의 초점 순서와 원본·속성·본문의 실제 스크롤 영역을 연결한다.

use super::*;
use crate::scroll_target::Target;

pub(super) struct Buttons
{
    pub(super) page: ScrollHandle,
    pub(super) history: Vec<FocusTarget>,
    options: [Target; 4],
    pub(super) include: [FocusTarget; PAGE],
    pub(super) verify: FocusTarget,
    pub(super) save: FocusTarget,
    pub(super) back: FocusTarget,
    pub(super) review: FocusTarget,
    pub(super) build: FocusTarget,
    pub(super) toggle: FocusTarget,
    pub(super) mode: FocusTarget,
}

/// @brief 오른쪽 속성의 탭 순서는 가로와 세로 배치에서 고정한다.
#[derive(Clone, Copy)]
pub(super) enum OptionButton
{
    Handoff,
    Archive,
    Sources,
    Rights,
}

impl OptionButton
{
    pub(super) fn order(self) -> isize
    {
        110 + self as isize
    }
}

/// @brief 속성이 본문 아래로 옮겨지면 이전 창에서 사용한 오른쪽 패널의 위치를 적용하지 않는다.
pub(super) fn option_scroll<'a>(page: &'a ScrollHandle, side: Option<&'a ScrollHandle>) -> &'a ScrollHandle
{
    side.unwrap_or(page)
}

impl Buttons
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: scroll.clone(),
            history: Vec::new(),
            options: std::array::from_fn(|i|
            {
                let key = [OptionButton::Handoff, OptionButton::Archive, OptionButton::Sources, OptionButton::Rights][i];
                let focus = cx.focus_handle().tab_index(key.order()).tab_stop(true);
                Target::new(focus, window, cx)
            }),
            include: std::array::from_fn(|i| FocusTarget::new(124 + 2 * i as isize, window, cx)),
            verify: FocusTarget::new(115, window, cx),
            save: FocusTarget::new(117, window, cx),
            back: FocusTarget::new(118, window, cx),
            review: FocusTarget::new(184, window, cx),
            build: FocusTarget::new(185, window, cx),
            toggle: FocusTarget::new(189, window, cx),
            mode: FocusTarget::new(193, window, cx),
        }
    }

    /// @brief 세로 배치에서는 별도 속성 스크롤이 없으므로 실제 본문 안에서 단추를 드러낸다.
    pub(super) fn option(&self, key: OptionButton, side: Option<&ScrollHandle>, button: Stateful<Div>) -> Div
    {
        let target = &self.options[key as usize];
        target.track(option_scroll(&self.page, side), button.track_focus(&target.focus))
    }

    /// @brief 공유 범위가 바뀌며 검토 목록이 사라져도 같은 초점의 새 위치를 다시 잰다.
    pub(super) fn changed(&self, key: OptionButton)
    {
        self.options[key as usize].request();
    }
}

impl HandoffView
{
    /// @brief 쪽 제한이 없는 ZIP 발행 이력은 현재 목록에 실제로 있는 행만 추적한다.
    pub(in crate::output_view) fn prepare_history(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let count = rows(&self.history["items"]).len();
        let targets = &mut self.buttons.history;
        targets.truncate(count);
        for index in targets.len()..count
        {
            targets.push(FocusTarget::new(75 + index as isize, window, cx));
        }
    }
}
