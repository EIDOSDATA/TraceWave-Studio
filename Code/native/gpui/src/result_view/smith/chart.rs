//! @brief 동일한 반사계수 좌표에 임피던스와 어드미턴스 격자를 그리고 마커를 선택한다.

use super::{SmithView, array, pair};
use crate::workspace::{Workspace, stroke};
use gpui::{App, Bounds, ClickEvent, Context, Div, KeyDownEvent, Pixels, Point, Role, SharedString, TextAlign, TextRun, Window,
    canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;
use tracewave_core::Project;

const MAX_EXTENT: f64 = 2.;

/// @brief 주파수 범위와 선택한 M1도 본문에 함께 들어오도록 실제 높이에서 여유를 뺀다.
pub(super) fn chart_height(viewport: Pixels) -> Pixels
{
    (viewport - px(84.)).clamp(px(140.), px(346.))
}

impl SmithView
{
    /// @brief 차트와 마커를 같은 변환으로 그리고 마우스 선택은 화면에 표시한 표본에 한정한다.
    pub(super) fn plot(&self, title: String, cx: &mut Context<Workspace>) -> Div
    {
        let values: Vec<_> = array(&self.page["points"]).iter().map(chart_point).collect();
        let chart = Chart::new(&values, self.admittance);
        let bounds = self.bounds.clone();
        let marker = self.marker;
        div().child(div().id("smith-chart").accessibility_id("smith-chart").role(Role::Image)
            .track_focus(&self.chart_focus.handle()).aria_label(title).w_full()
            .h(chart_height(self.viewport.bounds().size.height))
            .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd5deea))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, _, cx|
            {
                if !event.keystroke.modifiers.modified()
                    && workspace.update_results(|view, project|
                    {
                        view.smith.move_marker(project, &view.detail, &event.keystroke.key)
                    }) == Some(true)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|workspace, event: &ClickEvent, window, cx|
            {
                if let ClickEvent::Mouse(event) = event
                {
                    if let Some(handle) = workspace.update_results(|view, project|
                    {
                        view.smith.pick(project, &view.detail, event.up.position);
                        view.smith.chart_focus.handle()
                    })
                    {
                        handle.focus(window, cx);
                    }
                    cx.notify();
                }
            }))
            .child(canvas(move |rect, _, _| bounds.set(Some(rect)), move |rect, _, window, cx|
            {
                chart.paint(window, cx, rect, &values, marker);
            }).size_full()))
    }

    /// @brief 선택 반경 안에서 커서에 가장 가까운 기록을 선택한다.
    fn pick(&mut self, project: &Project, detail: &Value, cursor: Point<Pixels>)
    {
        if let Some(bounds) = self.bounds.get()
        {
            let points: Vec<_> = array(&self.page["points"]).iter().map(chart_point).collect();
            let chart = Chart::new(&points, self.admittance);
            let distance = |at|
            {
                let delta = chart.project(bounds, at) - cursor;
                f64::from(delta.x).hypot(f64::from(delta.y))
            };
            let nearest = points.iter().enumerate().filter_map(|(index, at)| at.map(|at| (index, distance(at))))
                .min_by(|(_, a), (_, b)| a.total_cmp(b));
            if let Some((index, gap)) = nearest
                && gap <= 16.
                && let Some(selected) = self.page["points"][index]["index"].as_u64()
                && let Ok(selected) = usize::try_from(selected)
            {
                self.read(project, detail, selected);
            }
        }
    }
}

/// @brief 표시 범위 밖인 표본과 가려진 표본 사이에 선을 잇지 않는다.
pub(super) fn chart_point(sample: &Value) -> Option<[f64; 2]>
{
    if sample["smith_valid"] != true
    {
        return None;
    }
    pair(&sample["gamma_ri"]).filter(|[real, imaginary]| real.hypot(*imaginary) <= MAX_EXTENT)
}

/// @brief 화면 범위를 넘는 값만 제외한 뒤 격자와 궤적의 공통 배율을 관리한다.
struct Chart
{
    extent: f64,
    admittance: bool,
}

impl Chart
{
    /// @brief 활성 영역이 있는 표본은 단위원 외부의 위치까지 표시한다.
    fn new(samples: &[Option<[f64; 2]>], admittance: bool) -> Self
    {
        let extent = samples.iter().flatten().map(|[r, i]| r.hypot(*i)).fold(1., f64::max);
        Self { extent, admittance }
    }

    /// @brief 가로·세로 비율을 유지하며 실제 반사계수를 화면 좌표로 옮긴다.
    fn project(&self, bounds: Bounds<Pixels>, [real, imaginary]: [f64; 2]) -> Point<Pixels>
    {
        let radius = (bounds.size.width.min(bounds.size.height) * 0.5 - px(12.)).max(px(1.)) / self.extent as f32;
        bounds.center() + point(radius * real as f32, radius * -imaginary as f32)
    }

    /// @brief 같은 반사계수 위에 임피던스 또는 부호를 회전한 어드미턴스 격자를 그린다.
    fn paint(&self, window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>, samples: &[Option<[f64; 2]>], marker: usize)
    {
        let orientation = if self.admittance
        {
            -1.
        }
        else
        {
            1.
        };
        let grid = |[real, imaginary]: [f64; 2]| self.project(bounds, [orientation * real, orientation * imaginary]);
        for resistance in [0., 0.2, 0.5, 1., 2., 5.]
        {
            let center = resistance / (1. + resistance);
            let radius = 1. / (1. + resistance);
            let circle = (0..=360).step_by(4).map(|degrees|
            {
                let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
                grid([center + radius * cos, radius * sin])
            });
            let color = if resistance == 0.
            {
                0x8599b2
            }
            else
            {
                0xccd9e8
            };
            stroke(window, circle, px(1.), rgb(color).into());
        }
        for reactance in [-5., -2., -1., -0.5, -0.2, 0.2, 0.5, 1., 2., 5.]
        {
            let arc = (0..100).map(|point_index|
            {
                let step = f64::from(point_index) / 100.;
                let real = step / (1. - step);
                let denominator = (real + 1.).powi(2) + reactance * reactance;
                grid([(real * real + reactance * reactance - 1.) / denominator, 2. * reactance / denominator])
            }).chain([grid([1., 0.])]);
            stroke(window, arc, px(1.), rgb(0xccd9e8).into());
        }
        stroke(window, [grid([-1., 0.]), grid([1., 0.])].into_iter(), px(1.), rgb(0x8599b2).into());
        for adjacent in samples.windows(2)
        {
            if let [Some(a), Some(b)] = adjacent
            {
                stroke(window, [self.project(bounds, *a), self.project(bounds, *b)].into_iter(), px(2.), rgb(0x0866d8).into());
            }
        }
        if let Some(Some(at)) = samples.get(marker)
        {
            let center = self.project(bounds, *at);
            window.paint_quad(fill(Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))), rgb(0xffffff)));
            window.paint_quad(fill(Bounds::new(center - point(px(2.), px(2.)), size(px(4.), px(4.))), rgb(0x125ca5)));
            paint_marker(window, cx, bounds, center);
        }
    }
}

/// @brief 차트의 모서리에서도 표식 문구 전체가 그림 안에 남도록 위치를 정한다.
fn paint_marker(window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>, center: Point<Pixels>)
{
    let run = TextRun { len:2, font:window.text_style().font(), color:rgb(0x1157b3).into(),
        background_color:None, underline:None, strikethrough:None };
    let line = window.text_system().shape_line(SharedString::from("M1"), px(12.), &[run], None);
    let height = line.ascent + line.descent;
    let x = if center.x + px(10.) + line.width() < bounds.right()
    {
        center.x + px(7.)
    }
    else
    {
        center.x - px(7.) - line.width()
    };
    let y = if center.y - height < bounds.top() + px(4.)
    {
        center.y + px(4.)
    }
    else
    {
        center.y - height
    };
    let _ = line.paint(point(x, y), height, TextAlign::Left, None, window, cx);
}
