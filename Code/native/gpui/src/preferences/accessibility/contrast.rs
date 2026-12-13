//! @brief 화면에 실제 사용하는 RGB 쌍의 상대 휘도비와 입력 초점 색상을 계산한다.

/// @brief Windows가 제공하는 본문과 선택의 전경·배경을 한 쌍씩 보존한다.
#[derive(Clone, Copy)]
pub(crate) struct SystemColors
{
    pub(crate) background: u32,
    pub(crate) foreground: u32,
    pub(crate) selection: u32,
    pub(crate) selection_text: u32,
}

impl SystemColors
{
    /// @brief 선택 배경이 창 바탕과 유사하면 더 잘 보이는 시스템 글자색으로 초점 외곽선만 보강한다.
    pub(crate) fn focus_border(self) -> u32
    {
        let current = ratio(self.background, self.selection);
        if current < 3. && ratio(self.background, self.foreground) > current
        {
            return self.foreground;
        }
        self.selection
    }
}

/// @brief 색상 코드의 선형 sRGB 상대 휘도를 계산한다.
fn luminance(rgb: u32) -> f64
{
    let channel = |shift: u32|
    {
        let value = f64::from((rgb >> shift) & 255) / 255.;
        if value <= 0.04045
        {
            value / 12.92
        }
        else
        {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// @brief 불투명한 두 색상의 계산값이며 실제 모니터나 보조기술의 검수 결과와 구별한다.
pub(super) fn ratio(foreground: u32, background: u32) -> f64
{
    let text = luminance(foreground);
    let fill = luminance(background);
    (text.max(fill) + 0.05) / (text.min(fill) + 0.05)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 색상을 바꿔 읽어도 같은 값을 표시하며 검정과 흰색의 양 끝값을 보존한다.
    #[test]
    fn opaque_color_contrast_has_known_limits()
    {
        assert_eq!(ratio(0x20344c, 0x20344c), 1.);
        assert!((ratio(0, 0xffffff) - 21.).abs() < 1e-12);
        assert_eq!(ratio(0x1464ce, 0xffffff), ratio(0xffffff, 0x1464ce));
        assert!((ratio(0x777777, 0xffffff) - 4.47808945).abs() < 1e-7);
    }

    /// @brief 대비가 낮은 사용자 팔레트에서도 선택한 본문과 배경 값은 바꾸지 않는다.
    #[test]
    fn only_input_border_uses_the_clearer_system_color()
    {
        let palette = SystemColors
        {
            foreground: 0xffffff, background: 0, selection: 0x111111, selection_text: 0xffff00,
        };
        assert_eq!(palette.focus_border(), palette.foreground);
        assert_eq!(palette.selection, 0x111111);
        assert_eq!(palette.selection_text, 0xffff00);
        assert_eq!(SystemColors { selection: 0x00ffff, ..palette }.focus_border(), 0x00ffff);
        assert_eq!(SystemColors { foreground: 0, ..palette }.focus_border(), palette.selection);
    }
}
