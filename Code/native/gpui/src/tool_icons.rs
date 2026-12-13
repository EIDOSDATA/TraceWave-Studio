//! @brief 설계 도구의 크기와 글자색을 따르는 벡터 기호와 단축키 안내를 공용으로 제공한다.

use gpui::{App, Div, PathBuilder, Pixels, Point, canvas, div, point, prelude::*, px};

mod glyph;
mod tooltip;
#[cfg(test)]
mod tests;

use glyph::Segment;
pub(crate) use glyph::Icon;
pub(crate) use tooltip::hint;

/// @brief 논리 픽셀로 도구의 크기를 정하고 실제 화면 배율은 GPUI에 맡긴다.
fn edge(larger_controls: bool) -> f32
{
    if larger_controls
    {
        24.
    }
    else
    {
        16.
    }
}

/// @brief 16칸 도면을 한 번만 확대하고 작은 크기에서도 선과 여백이 구별되게 한다.
fn shape(kind: Icon, origin: Point<Pixels>, side: f32) -> PathBuilder
{
    let scale = side / 16.;
    let at = |x: f32, y: f32| point(origin.x + px(x * scale), origin.y + px(y * scale));
    let mut path = if kind == Icon::Select
    {
        PathBuilder::fill()
    }
    else
    {
        PathBuilder::stroke(px(scale + 0.5))
    };
    for segment in kind.segments()
    {
        match *segment
        {
            Segment::Move(x, y) => path.move_to(at(x, y)),
            Segment::Line(x, y) => path.line_to(at(x, y)),
            Segment::Curve(ax, ay, bx, by, x, y) => path.cubic_bezier_to(at(x, y), at(ax, ay), at(bx, by)),
            Segment::Close => path.close(),
        }
    }
    path
}

/// @brief 장식용 도형은 단추의 글자색과 초점 강조색을 상속하고 별도 입력이나 접근성 대상을 만들지 않는다.
pub(crate) fn icon(kind: Icon, cx: &App) -> Div
{
    let side = edge(crate::preferences::current(cx).larger_controls);
    div().size(px(side)).flex_none().child(canvas(|_, _, _| (), move |bounds, _, window, _|
    {
        let color = window.text_style().color;
        if let Ok(path) = shape(kind, bounds.origin, side).build()
        {
            window.paint_path(path, color);
        }
    }).size_full())
}
