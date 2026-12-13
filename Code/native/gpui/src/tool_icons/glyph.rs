//! @brief 도구를 글꼴이나 색에 의존하지 않는 서로 다른 윤곽으로 구별한다.

/// @brief 도구 기호는 실행 명령과 분리하며 기존 동작을 가진 단추에만 사용한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon
{
    Select,
    Line,
    Arc,
    Coordinates,
    Fit,
    ZoomIn,
    ZoomOut,
    Snap,
    Unit,
    Edit,
    Focus,
    Restore,
}

/// @brief 곡선 좌표는 두 제어점과 도착점 순서로 기록한다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Segment
{
    Move(f32, f32),
    Line(f32, f32),
    Curve(f32, f32, f32, f32, f32, f32),
    Close,
}

use Segment::{Close, Curve, Line, Move};

impl Icon
{
    /// @brief 직선과 원호는 같은 끝점을 두고 경로를 바꾼다. 도면 집중과 복원은 화살표 방향을 반대로 그린다.
    pub(super) fn segments(self) -> &'static [Segment]
    {
        match self
        {
            Self::Select => &[
                Move(2., 1.), Line(14., 8.5), Line(9., 9.), Line(12., 14.),
                Line(9.5, 15.), Line(6.5, 10.), Line(3.5, 14.), Close,
            ],
            Self::Line => &[
                Move(1.75, 11.75), Line(4.25, 11.75), Line(4.25, 14.25), Line(1.75, 14.25), Close,
                Move(4.25, 11.75), Line(11.75, 4.25),
                Move(11.75, 1.75), Line(14.25, 1.75), Line(14.25, 4.25), Line(11.75, 4.25), Close,
            ],
            Self::Arc => &[
                Move(1.75, 11.75), Line(4.25, 11.75), Line(4.25, 14.25), Line(1.75, 14.25), Close,
                Move(3., 11.75), Curve(3., 6.92, 6.92, 3., 11.75, 3.),
                Move(11.75, 1.75), Line(14.25, 1.75), Line(14.25, 4.25), Line(11.75, 4.25), Close,
            ],
            Self::Coordinates => &[
                Move(8., 3.), Curve(10.76, 3., 13., 5.24, 13., 8.), Curve(13., 10.76, 10.76, 13., 8., 13.),
                Curve(5.24, 13., 3., 10.76, 3., 8.), Curve(3., 5.24, 5.24, 3., 8., 3.), Close,
                Move(8., 1.), Line(8., 6.), Move(8., 10.), Line(8., 15.),
                Move(1., 8.), Line(6., 8.), Move(10., 8.), Line(15., 8.),
            ],
            Self::Fit => &[
                Move(1.75, 5.75), Line(1.75, 2.), Line(5.5, 2.),
                Move(10.5, 2.), Line(14.25, 2.), Line(14.25, 5.75),
                Move(14.25, 10.25), Line(14.25, 14.), Line(10.5, 14.),
                Move(5.5, 14.), Line(1.75, 14.), Line(1.75, 10.25),
                Move(4.75, 5.75), Line(11.25, 5.75), Line(11.25, 10.25), Line(4.75, 10.25), Close,
            ],
            Self::ZoomIn => &[
                Move(6.5, 1.75), Curve(9.12, 1.75, 11.25, 3.88, 11.25, 6.5),
                Curve(11.25, 9.12, 9.12, 11.25, 6.5, 11.25), Curve(3.88, 11.25, 1.75, 9.12, 1.75, 6.5),
                Curve(1.75, 3.88, 3.88, 1.75, 6.5, 1.75), Close, Move(9.85, 9.85), Line(14.5, 14.5),
                Move(4., 6.5), Line(9., 6.5), Move(6.5, 4.), Line(6.5, 9.),
            ],
            Self::ZoomOut => &[
                Move(6.5, 1.75), Curve(9.12, 1.75, 11.25, 3.88, 11.25, 6.5),
                Curve(11.25, 9.12, 9.12, 11.25, 6.5, 11.25), Curve(3.88, 11.25, 1.75, 9.12, 1.75, 6.5),
                Curve(1.75, 3.88, 3.88, 1.75, 6.5, 1.75), Close, Move(9.85, 9.85), Line(14.5, 14.5),
                Move(4., 6.5), Line(9., 6.5),
            ],
            Self::Snap => &[
                Move(2., 2.), Line(5.5, 2.), Line(5.5, 8.),
                Curve(5.5, 11.5, 10.5, 11.5, 10.5, 8.), Line(10.5, 2.), Line(14., 2.), Line(14., 8.),
                Curve(14., 11.32, 11.32, 14., 8., 14.), Curve(4.68, 14., 2., 11.32, 2., 8.), Close,
                Move(2., 5.5), Line(5.5, 5.5), Move(10.5, 5.5), Line(14., 5.5),
            ],
            Self::Unit => &[
                Move(1.5, 4.), Line(14.5, 4.), Line(14.5, 12.), Line(1.5, 12.), Close,
                Move(4.75, 4.), Line(4.75, 7.), Move(8., 4.), Line(8., 9.), Move(11.25, 4.), Line(11.25, 7.),
            ],
            Self::Edit => &[
                Move(2., 14.), Line(3., 10.), Line(11., 2.), Line(14., 5.), Line(6., 13.), Close,
                Move(8.75, 4.25), Line(11.75, 7.25), Move(8.5, 14.), Line(15., 14.),
            ],
            Self::Focus => &[
                Move(2., 6.), Line(2., 2.), Line(6., 2.), Move(2., 2.), Line(6., 6.),
                Move(10., 2.), Line(14., 2.), Line(14., 6.), Move(14., 2.), Line(10., 6.),
                Move(14., 10.), Line(14., 14.), Line(10., 14.), Move(14., 14.), Line(10., 10.),
                Move(6., 14.), Line(2., 14.), Line(2., 10.), Move(2., 14.), Line(6., 10.),
            ],
            Self::Restore => &[
                Move(2., 6.), Line(6., 6.), Line(6., 2.), Move(2., 2.), Line(6., 6.),
                Move(10., 2.), Line(10., 6.), Line(14., 6.), Move(14., 2.), Line(10., 6.),
                Move(14., 10.), Line(10., 10.), Line(10., 14.), Move(14., 14.), Line(10., 10.),
                Move(6., 14.), Line(6., 10.), Line(2., 10.), Move(2., 14.), Line(6., 10.),
            ],
        }
    }
}
