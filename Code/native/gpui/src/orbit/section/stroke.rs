//! @brief 기판과 선택한 도체 위에서도 절단 위치가 보이도록 단면선 양옆을 밝게 표시한다.

use gpui::{PathBuilder, Pixels, Point, Window, px, rgb};

/// @brief 안내 파선과 실제 교선의 중심선과 테두리를 동일한 선분으로 구성한다.
pub(in crate::orbit) struct SectionStroke
{
    border: PathBuilder,
    ink: PathBuilder,
}

impl SectionStroke
{
    /// @brief 각 변에 1.2 DIP의 흰 테두리를 두고 원래 선의 굵기를 유지한다.
    pub(in crate::orbit) fn new(width: f32) -> Self
    {
        Self
        {
            border: PathBuilder::stroke(px(width + 2.4)),
            ink: PathBuilder::stroke(px(width)),
        }
    }

    /// @brief 파선의 빈 구간과 떨어진 두 몸체 사이를 연결하지 않는다.
    pub(in crate::orbit) fn segment(&mut self, start: Point<Pixels>, end: Point<Pixels>)
    {
        for path in [&mut self.border, &mut self.ink]
        {
            path.move_to(start);
            path.line_to(end);
        }
    }

    /// @brief 교차하는 선에서도 테두리가 중심선을 덮지 않게 모든 테두리를 먼저 그린다.
    pub(in crate::orbit) fn paint(self, window: &mut Window, color: u32)
    {
        if let (Ok(border), Ok(ink)) = (self.border.build(), self.ink.build())
        {
            window.paint_path(border, rgb(0xffffff));
            window.paint_path(ink, rgb(color));
        }
    }
}
