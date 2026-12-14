//! @brief 표면층의 사각 개구만 같은 축척으로 비교하고 미정 좌표는 입력 행에 남긴다.

use super::{SurfaceEditor, Workspace, label};
use super::model::Fields;
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};

const WIDTH: f64 = 232.;
const HEIGHT: f64 = 148.;
const PADDING: f64 = 14.;

/// @brief 기판 좌표의 왼쪽 아래 모서리와 오른쪽 위 모서리다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Opening
{
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
}

impl Opening
{
    /// @brief 검토 전 입력에서 완전한 양의 치수만 사용하고 편집 문자열에는 쓰지 않는다.
    fn read(line: &str) -> Option<Self>
    {
        let mut columns = line.split_whitespace();
        let mut number = || columns.next()?.parse::<f64>().ok().filter(|value| value.is_finite());
        let (left, bottom, width, height) = (number()?, number()?, number()?, number()?);
        let right = left + width;
        let top = bottom + height;
        if columns.next().is_some() || !right.is_finite() || !top.is_finite() || right <= left || top <= bottom
        {
            return None;
        }
        Some(Self { left, bottom, right, top })
    }

    /// @brief 전체 개구의 외곽을 구해 두 축에 같은 확대율을 적용한다.
    fn union(self, other: Self) -> Self
    {
        Self
        {
            left: self.left.min(other.left),
            bottom: self.bottom.min(other.bottom),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
        }
    }

    /// @brief 화면 Y축만 뒤집는다. 수치 범위를 벗어나거나 점으로 축소되는 경우는 그리지 않는다.
    fn screen(self, bounds: Self) -> Option<[f32; 4]>
    {
        let width = bounds.right - bounds.left;
        let height = bounds.top - bounds.bottom;
        let scale = ((WIDTH - 2. * PADDING) / width).min((HEIGHT - 2. * PADDING) / height);
        let rect = [
            (WIDTH - width * scale) / 2. + (self.left - bounds.left) * scale,
            (HEIGHT - height * scale) / 2. + (bounds.top - self.top) * scale,
            (self.right - self.left) * scale,
            (self.top - self.bottom) * scale,
        ].map(|value| value as f32);
        if !rect.iter().all(|value| value.is_finite()) || rect[2] < 1. || rect[3] < 1.
        {
            return None;
        }
        Some(rect)
    }
}

/// @brief 입력 번호를 유지해 그림에 없는 개구도 원래 행에서 찾을 수 있게 한다.
fn preview(lines: &[String], stage: &str) -> Div
{
    let mut plot = div().relative().flex_none().w(px(WIDTH as f32)).h(px(HEIGHT as f32))
        .bg(rgb(0xf3f7fb)).overflow_hidden();
    for x in (0..WIDTH as i32).step_by(16)
    {
        plot = plot.child(div().absolute().left(px(x as f32)).w(px(1.)).h_full().bg(rgb(0xdbe6f1)));
    }
    for y in (0..HEIGHT as i32).step_by(16)
    {
        plot = plot.child(div().absolute().top(px(y as f32)).h(px(1.)).w_full().bg(rgb(0xdbe6f1)));
    }
    let bounds = lines.iter().filter_map(|line| Opening::read(line)).reduce(Opening::union);
    let mut skipped = Vec::new();
    for (index, line) in lines.iter().enumerate()
    {
        let n = index + 1;
        let Some([x, y, w, h]) = Opening::read(line).and_then(|item| item.screen(bounds?)) else
        {
            skipped.push(format!("{n}번"));
            continue;
        };
        plot = plot.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
            .border_1().border_color(rgb(0x145a91)).bg(gpui::rgba(0x77bde661)))
            .child(div().id(("surface-opening-mark", index)).accessibility_id(format!("surface-opening-mark-{index}"))
                .role(Role::Label).aria_value(format!("개구 {n} · X Y 폭 길이 (mm) · {line}"))
                .absolute().left(px(x - 8.)).top(px(y - 10.)).size(px(16.)).rounded_full()
                .bg(rgb(0x174d78)).text_color(rgb(0xffffff)).text_size(px(11.)).line_height(px(16.))
                .flex().items_center().justify_center().child(n.to_string()));
    }
    let count = lines.len() - skipped.len();
    let mut panel = div().flex().flex_col().gap_1().min_w_0()
        .child(label("surface-opening-summary", format!("{stage} · 개구 {count}개 표시 · 전체 {}개", lines.len())));
    if count > 0
    {
        panel = panel.child(div().flex().justify_center().child(plot))
            .child(label("surface-opening-orientation", "개구만 확대 · X 오른쪽 · Y 위쪽 · 번호는 입력 순서".into()));
    }
    if !skipped.is_empty()
    {
        let omitted = skipped.join(", ");
        panel = panel.child(label("surface-opening-omitted",
            format!("표시 제외 {omitted} · 미정값, 치수 또는 표시 범위를 확인하세요."))
            .text_color(rgb(0x824000)));
    }
    panel
}

impl SurfaceEditor
{
    /// @brief 원본은 별도 표로 유지한다. 검토 중에는 코어가 읽은 후보만 사용한다.
    pub(super) fn opening_preview(&self, cx: &Context<Workspace>) -> Div
    {
        if self.review.as_ref().is_some_and(|review| review.remove)
        {
            return div().child(label("surface-opening-removed", "선택한 표면층과 개구를 함께 삭제합니다.".into()));
        }
        if self.review.is_some() || self.applied.is_some()
        {
            let stage = if self.applied.is_some()
            {
                "적용한 배치"
            }
            else
            {
                "검토한 배치"
            };
            return match Fields::read(self.report())
            {
                Ok(fields) => preview(&fields.openings, stage),
                Err(_) => div().child(label("surface-opening-unavailable", "개구 정보를 확인할 수 없습니다.".into())),
            };
        }
        match self.draft.current(cx)
        {
            Ok(fields) => preview(&fields.openings, "입력 중인 배치"),
            Err(_) => div().child(label("surface-opening-composing", "입력 확정 후 개구를 표시합니다.".into())),
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::Opening;

    /// @brief 미정 좌표, 잘못된 행, 수치 범위 초과를 원점의 도형으로 대체하지 않는다.
    #[test]
    fn incomplete_or_invalid_rows_are_not_drawn()
    {
        for row in ["8 - 2 3", "4 5 6", "4 5 6 7 8", "1 1 0 2", "1 1 -2 2", "NaN 1 1 1", "1e308 1 1e308 1"]
        {
            assert!(Opening::read(row).is_none());
        }
        let tiny = Opening::read("0 0 0.0001 0.1").unwrap();
        let far = Opening::read("1000 1000 1 2").unwrap();
        assert!(tiny.screen(tiny.union(far)).is_none());
    }

    /// @brief 음수 좌표를 포함한 직사각형의 폭과 길이 비율, 위아래 위치를 비교한다.
    #[test]
    fn both_axes_use_one_scale_and_y_points_up()
    {
        let bottom = Opening::read("-2 -3 4 2").unwrap();
        let top = Opening::read("1 1 1 2").unwrap();
        let bounds = bottom.union(top);
        let [x, y, w, h] = bottom.screen(bounds).unwrap();
        let [x2, y2, w2, h2] = top.screen(bounds).unwrap();
        assert!(x2 > x && y2 < y);
        assert_eq!(w, 2. * h);
        assert_eq!(w2 * 4., w);
        assert_eq!(h2, h);
    }
}
