//! @brief 직렬 경로와 접지 분기를 구분하고 실장 상태에 맞는 이상 소자 기호를 그린다.

use crate::workspace::stroke;
use gpui::{Bounds, Pixels, Point, Window, fill, point, px, rgb, size};
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Symbol
{
    Resistor,
    Inductor,
    Capacitor,
    Short,
    Open,
    NotFitted,
}

impl Symbol
{
    /// @brief 실장 상태가 소자 종류보다 우선하며 알 수 없는 항목에 임의 소자를 그리지 않는다.
    pub(super) fn read(kind: &str, state: &str) -> Option<Self>
    {
        match (state, kind)
        {
            ("connected", "R") => Some(Self::Resistor),
            ("connected", "L") => Some(Self::Inductor),
            ("connected", "C") => Some(Self::Capacitor),
            ("short", _) => Some(Self::Short),
            ("open", _) => Some(Self::Open),
            ("dnp", _) => Some(Self::NotFitted),
            _ => None,
        }
    }

    /// @brief 모든 소자는 같은 입력 방향을 사용하고 병렬 분기는 주 경로를 끊지 않는다.
    pub(super) fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, shunt: bool, missing: bool)
    {
        let width = f64::from(bounds.size.width) as f32;
        let height = f64::from(bounds.size.height) as f32;
        if width <= 0. || height <= 0.
        {
            return;
        }
        let axis = bounds.origin + point(px(width * 0.5), px(height * 0.2));
        let ink = if missing
        {
            0x994500
        }
        else
        {
            0x20344c
        };
        let pencil = |window: &mut Window, points: &[Point<Pixels>]|
        {
            stroke(window, points.iter().copied(), px(1.65), rgb(ink).into());
        };
        let at = |x, y| axis + point(px(x), px(y));
        let half = if shunt
        {
            height * 0.32
        }
        else
        {
            width * 0.5
        };
        let length = (half * 0.76).min(25.);
        let local = |along: f32, across: f32|
        {
            if shunt
            {
                at(-across, half + along)
            }
            else
            {
                at(along, across)
            }
        };
        let line = |window: &mut Window, a: f32, b: f32|
        {
            pencil(window, &[local(a, 0.), local(b, 0.)]);
        };
        if shunt
        {
            pencil(window, &[at(-width * 0.5, 0.), at(width * 0.5, 0.)]);
            window.paint_quad(fill(Bounds::new(at(-2.25, -2.25), size(px(4.5), px(4.5))), rgb(ink)));
            for (offset, radius) in [(0., 10.), (4., 6.5), (8., 3.)]
            {
                pencil(window, &[local(half + offset, -radius), local(half + offset, radius)]);
            }
        }
        match self
        {
            Self::Resistor | Self::Inductor =>
            {
                line(window, -half, -length);
                let steps = if self == Self::Resistor
                {
                    12
                }
                else
                {
                    48
                };
                let points = (0..=steps).map(|index|
                {
                    let fraction = index as f32 / steps as f32;
                    let offset = if self == Self::Resistor
                    {
                        (fraction * 6. * PI).sin() * 5.
                    }
                    else
                    {
                        -(fraction * 4. * PI).sin().abs() * 9.
                    };
                    local((fraction * 2. - 1.) * length, offset)
                }).collect::<Vec<_>>();
                pencil(window, &points);
                line(window, length, half);
            }
            Self::Capacitor =>
            {
                line(window, -half, -3.);
                line(window, 3., half);
                for x in [-3., 3.]
                {
                    pencil(window, &[local(x, -9.), local(x, 9.)]);
                }
            }
            Self::Short => line(window, -half, half),
            Self::Open | Self::NotFitted =>
            {
                line(window, -half, -7.);
                line(window, 7., half);
                if self == Self::NotFitted
                {
                    pencil(window, &[local(-4., -4.), local(4., 4.)]);
                    pencil(window, &[local(-4., 4.), local(4., -4.)]);
                }
                else
                {
                    pencil(window, &[local(-7., 0.), local(5., -7.)]);
                }
            }
        }
    }
}
