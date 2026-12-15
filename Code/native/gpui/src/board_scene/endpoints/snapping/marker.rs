//! @brief 스냅 후보를 색상에 의존하지 않고 도형별 기호로 표시한다.

use super::{Anchor, PickedPoint, Projection};
use crate::workspace::stroke;
use gpui::{Window, point, px, rgb};

impl PickedPoint
{
    /// @brief 확대율과 관계없이 끝점은 마름모, 중점은 삼각형, 중심은 원과 중심점, 교차점은 사각형 안의 빗금 두 개, 격자는 십자로 그린다.
    pub(crate) fn paint(self, window: &mut Window, projection: &Projection)
    {
        let Some(anchor) = self.anchor else
        {
            return;
        };
        let center = projection.apply(self.position);
        let offset = |x, y| center + point(px(x), px(y));
        for (width, color) in [(px(4.), rgb(0xffffff).into()), (px(2.), rgb(0x057e71).into())]
        {
            match anchor
            {
                Anchor::Endpoint { .. } =>
                {
                    stroke(window, [offset(-8., 0.), offset(0., -8.), offset(8., 0.), offset(0., 8.),
                        offset(-8., 0.)].into_iter(), width, color);
                }
                Anchor::Midpoint { .. } =>
                {
                    stroke(window, [offset(0., -8.), offset(8., 6.), offset(-8., 6.), offset(0., -8.)].into_iter(), width, color);
                }
                Anchor::ArcCenter { .. } =>
                {
                    let ring = (0..=32).map(|index|
                    {
                        let (sin, cos) = (std::f32::consts::TAU * index as f32 / 32.).sin_cos();
                        offset(8. * cos, 8. * sin)
                    });
                    stroke(window, ring, width, color);
                    stroke(window, [offset(-2., 0.), offset(2., 0.)].into_iter(), width, color);
                    stroke(window, [offset(0., -2.), offset(0., 2.)].into_iter(), width, color);
                }
                Anchor::Intersection { .. } =>
                {
                    stroke(window, [offset(-7., -7.), offset(7., -7.), offset(7., 7.), offset(-7., 7.),
                        offset(-7., -7.)].into_iter(), width, color);
                    for sign in [-1., 1.]
                    {
                        stroke(window, [offset(-7., -7. * sign), offset(7., 7. * sign)].into_iter(), width, color);
                    }
                }
                Anchor::Grid =>
                {
                    stroke(window, [offset(-8., 0.), offset(8., 0.)].into_iter(), width, color);
                    stroke(window, [offset(0., -8.), offset(0., 8.)].into_iter(), width, color);
                }
            }
        }
    }
}
