//! @brief 미적용 입력 확인창의 본문만 스크롤하며 고정한 제목과 결정 단추를 유지한다.

use super::PendingTargetInput;
use crate::workspace::label;
use gpui::{Div, KeyDownEvent, Pixels, Role, Stateful, div, prelude::*, px};

impl PendingTargetInput
{
    /// @brief 줄바꿈과 배율을 반영한 실제 본문이 넘칠 때만 제목 옆에 이동 방법을 표시한다.
    pub(super) fn scroll_hint(&self) -> Option<Stateful<Div>>
    {
        if !overflows(self.body_scroll.max_offset().y)
        {
            return None;
        }
        let text = "Page Up · Page Down 한 쪽씩    Home · End 처음과 끝";
        Some(label("target-review-scroll-hint", text.to_owned()).text_xs().min_w_0())
    }

    /// @brief 창 크기나 내용이 바뀌어 안내의 표시 여부가 달라질 때만 다음 프레임을 갱신한다.
    pub(super) fn body(&self) -> Stateful<Div>
    {
        let scroll = self.body_scroll.clone();
        let shown = overflows(scroll.max_offset().y);
        div()
            .on_children_prepainted(move |_, window, _|
            {
                if shown != overflows(scroll.max_offset().y)
                {
                    window.on_next_frame(|window, _| window.refresh());
                }
            })
            .id(format!("target-review-body-{}", self.token)).accessibility_id("target-review-body")
            .role(Role::Group).aria_label("입력 검토 내용")
            .w_full().min_h_0().flex().flex_col().gap_3()
            .overflow_y_scroll().track_scroll(&self.body_scroll)
    }

    /// @brief 현재 결정 단추의 초점과 탭 순서를 바꾸지 않고 화면 밖의 비교 항목을 읽는다.
    pub(super) fn scroll_body(&self, event: &KeyDownEvent) -> bool
    {
        if event.keystroke.modifiers.modified()
        {
            return false;
        }
        let scroll = &self.body_scroll;
        let mut offset = scroll.offset();
        let Some(y) = destination(&event.keystroke.key, offset.y, scroll.bounds().size.height, scroll.max_offset().y) else
        {
            return false;
        };
        offset.y = y;
        scroll.set_offset(offset);
        true
    }
}

/// @brief 배율 변환으로 생기는 한 논리 픽셀 이내의 경계 오차를 제외한다.
fn overflows(maximum: Pixels) -> bool
{
    maximum > px(1.)
}

/// @brief 앞뒤 쪽이 조금 겹치도록 이동하고 본문의 첫 줄과 끝 줄에서 멈춘다.
fn destination(key: &str, current: Pixels, height: Pixels, maximum: Pixels) -> Option<Pixels>
{
    if !overflows(maximum) || height <= px(0.)
    {
        return None;
    }
    let step = height * 0.85;
    let next = match key
    {
        "pageup" => current + step,
        "pagedown" => current - step,
        "home" => px(0.),
        "end" => -maximum,
        _ => return None,
    };
    Some(next.clamp(-maximum, px(0.)))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 한 쪽씩 이동해도 빠지는 구간이 없고 제목과 하단 명령은 스크롤에 포함하지 않는다.
    #[test]
    fn pages_overlap_and_stop_at_the_body_edges()
    {
        let step = |key, y| destination(key, px(y), px(200.), px(310.));
        assert_eq!(step("pagedown", 0.), Some(px(-170.)));
        assert_eq!(step("pagedown", -170.), Some(px(-310.)));
        assert_eq!(step("pageup", -310.), Some(px(-140.)));
        assert_eq!(step("pageup", -140.), Some(px(0.)));
        assert_eq!(step("home", -310.), Some(px(0.)));
        assert_eq!(step("end", 0.), Some(px(-310.)));
    }

    /// @brief 짧은 표와 배치 전의 본문에서는 이동을 처리하지 않고 기존 명령을 통과시킨다.
    #[test]
    fn short_content_and_decision_keys_do_not_scroll()
    {
        assert!(!overflows(px(0.5)));
        assert_eq!(destination("pagedown", px(0.), px(200.), px(0.)), None);
        assert_eq!(destination("end", px(0.), px(0.), px(150.)), None);
        for key in ["tab", "escape", "enter", "space"]
        {
            assert_eq!(destination(key, px(-10.), px(200.), px(150.)), None);
        }
    }
}
