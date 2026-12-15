//! @brief 2D 도면과 3D 형상에서 같은 세로 휠 감도를 사용한다.

use gpui::ScrollDelta;

/// @brief 휠 한 번의 줄 수 설정과 무관하게 한 단계씩, 정밀 장치에서는 이동량에 비례해 확대한다.
pub(crate) fn wheel_steps(delta: ScrollDelta) -> Option<f64>
{
    let steps = match delta
    {
        ScrollDelta::Lines(lines) => f64::from(lines.y.clamp(-1.0, 1.0)),
        ScrollDelta::Pixels(pixels) => f64::from(pixels.y) / 96.0,
    };
    (steps.is_finite() && steps != 0.0).then_some(steps)
}

#[cfg(test)]
mod tests
{
    use super::{ScrollDelta, wheel_steps};
    use gpui::{point, px};

    /// @brief 가로 휠은 무시하고 줄 단위와 정밀 스크롤의 방향을 보존한다.
    #[test]
    fn wheel_steps_match_vertical_input()
    {
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(1., 0.))), None);
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(0., 3.))), Some(1.));
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(0., -3.))), Some(-1.));
        assert_eq!(wheel_steps(ScrollDelta::Pixels(point(px(0.), px(48.)))), Some(0.5));
    }
}
