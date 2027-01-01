//! @brief 실제 NF2FF 표본의 3D 망과 방향 선택, 정투영 회전 및 확대를 제공한다.

mod camera;
mod legend;
mod mesh;
#[cfg(test)]
mod tests;

use super::{FLOOR_DB, PatternView, status};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, Workspace, control};
use camera::{Camera, Motion};
use gpui::{ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Pixels, Role, ScrollEvent, Size, Stateful, Window,
    canvas, div, prelude::*, px, relative, rems, rgb};
use mesh::Mesh;
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::RadiationPattern;
use uuid::Uuid;

/// @brief 3D 망의 반경과 색은 지향성·이득의 절대 최댓값을 눈금에 더하지 않는다.
pub(super) fn scale(decibels: bool) -> String
{
    let range = super::layout::scale_text(decibels, None);
    if decibels
    {
        return format!("상대 {range}");
    }
    range
}

const TOOLS: [(&str, &str, Motion); 7] = [
    ("radiation-surface-left", "왼쪽 회전", Motion::Left),
    ("radiation-surface-right", "오른쪽 회전", Motion::Right),
    ("radiation-surface-up", "위로 회전", Motion::Up),
    ("radiation-surface-down", "아래로 회전", Motion::Down),
    ("radiation-surface-zoom-in", "확대", Motion::ZoomIn),
    ("radiation-surface-zoom-out", "축소", Motion::ZoomOut),
    ("radiation-surface-reset", "보기 초기화", Motion::Reset),
];

/// @brief 시점과 버튼의 초점은 관측 주파수 및 원본 방향 선택과 별도로 보관한다.
pub(super) struct SurfaceView
{
    camera: Camera,
    tools: [FocusTarget; TOOLS.len()],
}

impl SurfaceView
{
    /// @brief 같은 원본에서 2D와 3D를 오갈 때 조작 초점과 시점을 유지한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            camera: Camera::default(),
            tools: std::array::from_fn(|index| FocusTarget::new(index as isize, window, cx)),
        }
    }

    /// @brief 새 원본으로 전환할 때만 직전 시점을 초기화한다.
    pub(super) fn reset(&mut self)
    {
        self.camera = Camera::default();
    }
}

/// @brief 짧은 화면에서 시점과 색 범례는 망 옆에 두며, 세로 배치에서는 그 높이를 먼저 확보한다.
fn surface_layout(viewport: Size<Pixels>) -> (Pixels, bool)
{
    let beside = viewport.height < px(570.) && viewport.width >= px(600.);
    let reserve = if beside { px(16.) } else { px(220.) };
    ((viewport.height - reserve).clamp(px(140.), px(350.)), beside)
}

impl PatternView
{
    /// @brief 도구 단추에서 차트로 이동하면 격자와 현재 시점, 선택 반경과 절대 이득을 함께 드러낸다.
    pub(super) fn surface_figure(
        &self, pattern: Rc<RadiationPattern>, marker: [usize; 2], name: &str, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let camera = self.surface.camera;
        let decibels = self.decibels;
        let floor = decibels.then_some(FLOOR_DB);
        let panel = div().id("radiation-surface-view").w_full().min_w_0().flex().flex_col().gap_1();
        let Some(mesh) = Mesh::new(&pattern, marker, floor, camera) else
        {
            return panel.child(status("radiation-surface-unavailable", "선택한 격자에 표시할 방사 표본이 없습니다.".to_owned()));
        };
        let [theta, phi] = marker;
        let scale = legend::chart_scale(name, decibels);
        let absolute = legend::absolute_reading(name, pattern.peak_dbi, pattern.sample(theta, phi));
        let direction = format!("{name} · θ {}° · φ {}°", pattern.theta_deg[theta], pattern.phi_deg[phi]);
        let caption = format!("3D 방사 격자 · θ {}개 · φ {}개 · 선택 θ {}°, φ {}° · {scale} · 배율 {}%",
            pattern.theta_deg.len(), pattern.phi_deg.len(), pattern.theta_deg[theta], pattern.phi_deg[phi], camera.percent);
        let record = mesh.record;
        let (height, beside) = surface_layout(self.viewport.bounds().size);
        let direction = status("radiation-surface-direction", direction).text_color(rgb(0x1157b3));
        let edges = status("radiation-surface-edges", format!("격자 선분 {}개", pattern.surface_edges().count()));
        let angles = status("radiation-surface-camera", format!("정투영 · 회전 {}° · 고도 {}°", camera.yaw, camera.pitch));
        let zoom = status("radiation-surface-zoom", format!("배율 {}%", camera.percent));
        let legend = legend::render(record, decibels, name, absolute);
        let plot = chart(pattern, Rc::new(mesh), caption, &self.chart_focus, self.request, cx).h(height).flex_none();
        let area = div().id("radiation-pattern-figure-area").anchor_scroll(Some(self.chart_anchor.clone()))
            .min_w_0().w_full().flex();
        let row = || div().min_w_0().flex().flex_wrap().items_center().gap_x_2().gap_y_1();
        let figure = if beside
        {
            let readings = div().min_w_0().flex_1().flex().flex_col().gap_1().line_height(rems(18. / 16.))
                .child(row().child(direction).child(edges))
                .child(row().child(angles).child(zoom))
                .child(legend);
            area.items_center().gap_2().child(plot.w(relative(0.38))).child(readings)
        }
        else
        {
            area.flex_col().gap_1().child(row().child(direction).child(angles).child(zoom).child(edges))
                .child(plot.w_full()).child(legend)
        };
        panel.child(self.surface.controls(self.request, cx))
            .child(figure)
            .child(status("radiation-surface-basis", "X 빨강 · Y 초록 · Z 파랑 · 점은 선택한 NF2FF 기록 방향".to_owned()))
            .child(div().id("radiation-surface-help").accessibility_id("radiation-surface-help")
                .role(Role::Label).aria_value("격자점 선택 · 방향키 회전 · PageUp과 PageDown 또는 Ctrl+휠로 확대·축소 · Home 초기화")
                .flex().flex_wrap().gap_x_3().text_sm().text_color(rgb(0x425970))
                .children(["격자점 선택", "방향키 회전", "PageUp·PageDown 또는 Ctrl+휠 줌", "Home 초기화"]
                    .into_iter().map(|hint| div().child(hint))))
    }
}

impl SurfaceView
{
    /// @brief 한 도구 모음 안에서 회전·확대·초기화 순서로 이동한 뒤 차트에 진입한다.
    fn controls(&self, request: Uuid, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id(format!("radiation-surface-tools-{request}")).accessibility_id("radiation-surface-tools")
            .role(Role::Group).aria_label("3D 보기 조절").tab_group().tab_index(48).tab_stop(false)
            .flex().flex_wrap().gap_1()
            .children(TOOLS.into_iter().enumerate().map(|(index, (id, title, motion))|
            {
                let button = control(id, title, index as isize).px_1().py_1().text_sm();
                self.tools[index].track(command(button, cx, move |view, _|
                {
                    if view.pattern.show_surface && view.pattern.accepts(view.tab, request)
                    {
                        view.pattern.surface.camera.apply(motion);
                    }
                    None
                }))
            }))
    }
}

/// @brief 사용자가 보는 좌표에서만 직접 표본을 선택하고 일반 스크롤은 작업대에 남긴다.
fn chart(
    pattern: Rc<RadiationPattern>, mesh: Rc<Mesh>, caption: String, focus: &FocusHandle, request: Uuid, cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let bounds = Rc::new(Cell::new(None));
    let painted = bounds.clone();
    let points = mesh.clone();
    let source = pattern.clone();
    let target = focus.clone();
    let active = move |workspace: &Workspace|
    {
        workspace.visible_results().is_some_and(|(view, _)|
        {
            view.pattern.show_surface && view.pattern.accepts(view.tab, request)
        })
    };
    div().id(format!("radiation-surface-chart-{request}")).accessibility_id("radiation-surface-chart")
        .role(Role::Image).aria_label(caption).track_focus(focus).overflow_hidden()
        .bg(rgb(0xf8fafc)).border_1().border_color(rgb(0xd5deea))
        .focus(|style| style.border_color(rgb(0x1464ce)))
        .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, _, cx|
        {
            if active(workspace) && !event.keystroke.modifiers.modified()
                && let Some(motion) = Motion::from_key(&event.keystroke.key)
            {
                workspace.update_results(|view, _| view.pattern.surface.camera.apply(motion));
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_scroll(cx.listener(move |workspace, event: &ScrollEvent, _, cx|
        {
            let delta = event.delta.pixel_delta(px(20.)).y;
            if active(workspace) && event.modifiers.control && !event.modifiers.alt && delta != px(0.)
            {
                let motion = if delta > px(0.)
                {
                    Motion::ZoomIn
                }
                else
                {
                    Motion::ZoomOut
                };
                workspace.update_results(|view, _| view.pattern.surface.camera.apply(motion));
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx|
        {
            if active(workspace) && let ClickEvent::Mouse(event) = event && let Some(area) = bounds.get()
            {
                if let Some([theta, phi]) = points.pick(area, event.up.position)
                {
                    workspace.update_results(|view, _|
                    {
                        if view.pattern.show_surface && view.pattern.pattern.as_ref().is_some_and(|current| Rc::ptr_eq(current, &source))
                        {
                            view.radiation.select_direction(theta, phi);
                        }
                    });
                }
                target.focus(window, cx);
                cx.notify();
            }
        }))
        .child(canvas(move |area, _, _| painted.set(Some(area)), move |area, _, window, cx|
        {
            mesh.paint(window, cx, area, &pattern);
        }).size_full())
}
