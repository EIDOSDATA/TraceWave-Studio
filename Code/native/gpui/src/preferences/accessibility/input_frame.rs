//! @brief 메모와 공용 입력란의 초점 테두리를 그리면서 글자와 한글 조합 위치를 고정한다.

use super::{DesktopPreferences, SystemColors};
use gpui::{Styled, px, rgb};

/// @brief 한 면의 테두리와 안쪽 여백을 더한 거리는 초점을 옮겨도 일정하다.
#[derive(Clone, Copy)]
pub(crate) struct InputFrame
{
    pub(super) color: u32,
    pub(super) width: f32,
    padding_x: f32,
    padding_y: f32,
}

impl InputFrame
{
    /// @brief Windows 대비 색상을 사용할 때는 초점 색과 일반 테두리 색이 같아도 두께로 구별한다.
    pub(crate) fn new(header: bool, focused: bool, settings: DesktopPreferences, colors: Option<SystemColors>) -> Self
    {
        let (normal_width, inset_x, inset_y, accent) = if header
        {
            (1., 9., 5., 0x1464ce)
        }
        else
        {
            (2., 12., 12., 0x24679a)
        };
        let strong = settings.strong_input_focus || colors.is_some();
        let width = if focused && strong
        {
            4.
        }
        else
        {
            normal_width
        };
        let color = match (focused, colors)
        {
            (false, Some(palette)) => palette.foreground,
            (true, Some(palette)) => palette.focus_border(),
            (false, None) => 0x758aa2,
            (true, None) if strong => 0x172e4a,
            (true, None) => accent,
        };
        Self { color, width, padding_x: inset_x - width, padding_y: inset_y - width }
    }

    /// @brief 기본 모양과 초점 모양에 같은 배치 규칙을 적용한다.
    pub(crate) fn apply<S: Styled>(self, style: S) -> S
    {
        style.border(px(self.width)).border_color(rgb(self.color))
            .px(px(self.padding_x)).py(px(self.padding_y))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use crate::preferences::accessibility::contrast::ratio;

    /// @brief 본창과 분리 창의 일반·강조 상태에서 글자 시작점과 내용 너비가 변하지 않는다.
    #[test]
    fn focus_preserves_text_insets_and_contrast()
    {
        for (header, normal, x, y) in [(true, 1., 9., 5.), (false, 2., 12., 12.)]
        {
            for strong_input_focus in [false, true]
            {
                let settings = DesktopPreferences { strong_input_focus, ..Default::default() };
                for focused in [false, true]
                {
                    let frame = InputFrame::new(header, focused, settings, None);
                    let width = if focused && strong_input_focus
                    {
                        4.
                    }
                    else
                    {
                        normal
                    };
                    assert_eq!(frame.width, width);
                    assert_eq!(frame.width + frame.padding_x, x);
                    assert_eq!(frame.width + frame.padding_y, y);
                    assert!(ratio(frame.color, 0xffffff) >= 3.);
                    if !header
                    {
                        assert!(ratio(frame.color, 0xf1f5f9) >= 3.);
                    }
                }
            }
        }
    }

    /// @brief 선택 배경 대비가 낮아 전경색을 쓸 때도 테두리 두께만으로 초점을 식별할 수 있다.
    #[test]
    fn fallback_color_still_has_a_visible_focus_change()
    {
        let colors = SystemColors
        {
            foreground: 0xffffff, background: 0, selection: 0x111111, selection_text: 0xffff00,
        };
        for (header, normal) in [(true, 1.), (false, 2.)]
        {
            let idle = InputFrame::new(header, false, DesktopPreferences::default(), Some(colors));
            let active = InputFrame::new(header, true, DesktopPreferences::default(), Some(colors));
            assert_eq!(idle.color, colors.foreground);
            assert_eq!(active.color, idle.color);
            assert_eq!(idle.width, normal);
            assert_eq!(active.width, 4.);
            assert_eq!(idle.padding_x + idle.width, active.padding_x + active.width);
            assert_eq!(idle.padding_y + idle.width, active.padding_y + active.width);
        }
    }

    /// @brief 원래 선택색이 선명한 시스템 테마에서는 사용자의 선택색을 유지한다.
    #[test]
    fn system_accent_keeps_its_color_and_strong_width()
    {
        let colors = SystemColors
        {
            foreground: 0xffffff, background: 0, selection: 0x00ffff, selection_text: 0,
        };
        let active = InputFrame::new(true, true, DesktopPreferences::default(), Some(colors));
        assert_eq!(active.color, colors.selection);
        assert_eq!(active.width, 4.);
    }
}
