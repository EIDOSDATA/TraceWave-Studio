//! @brief 선택한 저장 조건의 실제 계산 격자를 화면 작업으로 읽고 축별로 나타낸다.

use super::{AXES, Section, Workspace, label, named_control, rows, section_title, shown, text};
use crate::result_view::table_with_spans;
use crate::workspace::scroll_focus;
use gpui::{FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window};
use gpui::{AccessibleAction, Bounds, Context, Div, Role, canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;
use uuid::Uuid;

mod clearance;
mod interval;
mod local_mesh;

use interval::Selection;

/// @brief 세 축의 초점이 이동하면 같은 계산의 개정·격자 수량·식별값과 선택 단추를 함께 보여 준다.
pub(super) struct AxisNavigation
{
    handles: [FocusHandle; AXES.len()],
    anchor: ScrollAnchor,
    _scroll: [Subscription; AXES.len()],
}

impl AxisNavigation
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let handles: [FocusHandle; AXES.len()] = std::array::from_fn(|index|
            cx.focus_handle().tab_index(56 + index as isize).tab_stop(true));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let watchers = handles.each_ref().map(|handle| scroll_focus(handle, &anchor, window, cx));
        Self { handles, anchor, _scroll: watchers }
    }
}

pub(super) enum MeshPreview
{
    Running(Uuid),
    Ready
    {
        request: Uuid,
        condition: Uuid,
        report: Value,
        axis: usize,
        interval: Option<Selection>,
        gap: Option<usize>,
        rule: Option<usize>,
    },
    Failed(String),
}

impl MeshPreview
{
    pub(super) fn render(&self, section: Section, cx: &mut Context<Workspace>) -> Div
    {
        self.render_with_axes(section, None, cx)
    }

    pub(super) fn render_with_axes(&self, section: Section, axes: Option<&AxisNavigation>, cx: &mut Context<Workspace>) -> Div
    {
        let heading = if section == Section::Output { "기록 조건 상세 검토" } else { "계산 격자 미리보기" };
        let pane = div().w_full().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title(heading));
        match self
        {
            Self::Running(_) => pane.child(div().id("solver-mesh-running").accessibility_id("solver-mesh-running")
                .role(Role::Status).aria_label("격자를 계산 중입니다.").child("격자를 계산 중입니다.")),
            Self::Failed(error) => pane.child(div().id("solver-mesh-error").accessibility_id("solver-mesh-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())),
            Self::Ready { report, .. } if section == Section::Output && report["mesh"].is_object() =>
                pane.child(label("solver-output-preview-revision", format!("미리보기 개정 {}", text(&report["revision_id"]))))
                    .child(super::output_review::budget(report))
                    .when(report["field_recording"].is_object(), |pane| pane.child(super::field_recording::calculated(&report["field_recording"])))
                    .when(report["radiation_recording"].is_object(), |pane| pane.child(super::radiation_recording::calculated(&report["radiation_recording"]))),
            Self::Ready { request, report, axis, interval, gap, rule, .. } if report["mesh"].is_object() =>
                pane.child(mesh_detail(*request, report, *axis, interval.as_ref(), *gap, *rule, axes, cx)),
            Self::Ready { report, .. } =>
            {
                let title = if section == Section::Output { "기록 준비 차단" } else { "격자 계산 차단" };
                pane.child(blockers(report, title))
            }
        }
    }
}

pub(super) fn blockers(report: &Value, title: &'static str) -> Div
{
    let issues = rows(&report["blocking_diagnostics"]);
    let pane = div().flex().flex_col().gap_2()
        .child(label("solver-mesh-revision", format!("미리보기 개정 {}", text(&report["revision_id"]))))
        .child(label("solver-mesh-blocking-total", format!("계산 차단 {}건", shown(&report["blocking_total"], ""))));
    let data = issues.iter().enumerate().map(|(index, issue)| {
        let message = text(&issue["message_ko"]);
        let path = issue["details"]["field_path"].as_str().unwrap_or("");
        (format!("solver-mesh-blocker-{index}"), vec![text(&issue["code"]).to_owned(), message.to_owned(), path.to_owned()])
    }).collect();
    pane.when_some(grid_status(issues), |pane, reason| pane.child(
        div().id("solver-mesh-native-blocked").accessibility_id("solver-mesh-native-blocked")
            .role(Role::Alert).aria_label(reason).p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x804000)).child(reason)))
        .child(table_with_spans("solver-mesh-blockers", title, &["코드", "진단", "입력 위치"], &[2, 5, 3], data))
}

/// @brief 네이티브 계산이 실제로 거부한 설정에만 구체적인 미지원 사유를 덧붙인다.
fn grid_status(issues: &[Value]) -> Option<&'static str>
{
    issues.iter().filter(|issue| issue["code"] == "E_UNSUPPORTED").find_map(|issue|
    {
        match issue["details"]["field_path"].as_str()
        {
            Some("settings.symmetry_plane") =>
                Some("급전 PEC 대칭 반영역을 지원하지 않아 격자를 생성하지 않았습니다. 일반 PEC 경계와 구분됩니다."),
            Some("settings.local_mesh") =>
                Some("급전과 명시 간극만 계산할 수 있습니다. 비아·개구 규칙을 생략한 대체 격자는 생성하지 않습니다."),
            _ => None,
        }
    })
}

/// @brief 실제 세 축의 선 개수로 셀 수를 확인한다. 미리보기의 격자점 개수와 구분한다.
fn grid_extent(mesh: &Value) -> Option<String>
{
    let line_counts = AXES.map(|(key, _)| rows(&mesh["lines_mm"][key]).len());
    let cells = line_counts.into_iter().try_fold(1usize, |total, lines|
    {
        total.checked_mul(lines.checked_sub(1)?).filter(|count| *count > 0)
    })?;
    let [x, y, z] = line_counts;
    Some(format!("격자선 X {x} · Y {y} · Z {z}개   셀 {cells}개"))
}

fn mesh_detail(request: Uuid, report: &Value, active: usize, selected: Option<&Selection>, gap: Option<usize>, rule: Option<usize>,
    axes: Option<&AxisNavigation>, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    let (key, axis_name) = AXES[active];
    let mesh = &report["mesh"];
    let axis = &mesh["axes"][key];
    let lines: Vec<_> = rows(&mesh["lines_mm"][key]).iter().filter_map(Value::as_f64).collect();
    let inner = range(&axis["pml_inner_mm"]);
    let model = range(&mesh["model_bounds_mm"][active]);
    let intervals = rows(&mesh["interval_report"]["intervals"]);
    let rules = rows(&mesh["local_mesh_report"]["rules"]);
    let selected_interval = selected.and_then(|selection| intervals.get(selection.index));
    let highlighted = selected_interval.and_then(|interval| range(&interval["bounds_mm"]));
    let comparisons = [
        ("격자선", format!("{}개", lines.len())),
        ("최소 셀 폭", shown(&axis["min_cell_mm"], "mm")),
        ("최대 셀 폭", shown(&axis["max_cell_mm"], "mm")),
        ("최소면 경계", boundary(axis, 0)),
        ("최대면 경계", boundary(axis, 1)),
        ("기판과 최소면 사이", boundary_clearance(axis, 0)),
        ("기판과 최대면 사이", boundary_clearance(axis, 1)),
    ];
    let data = comparisons.into_iter().enumerate().map(|(index, (title, value))|
        (format!("solver-mesh-axis-row-{index}"), vec![title.to_owned(), value])).collect();
    let interval_panel = div().flex().flex_col().gap_1()
        .child(section_title("계산 구간"))
        .child(interval_controls(request, report, intervals, selected, cx))
        .when_some(selected_interval, |pane, interval| pane.child(interval_detail(interval)))
        .child(grid_strip(axis_name, lines, model, highlighted, inner,
            [axis["pml_cells"][0].as_u64(), axis["pml_cells"][1].as_u64()]));
    let interval_panel = if let Some(selection) = selected
    {
        selection.track(interval_panel)
    }
    else
    {
        interval_panel
    };
    let summary = div().id("solver-mesh-axis-summary").flex().flex_col().gap_1().min_w_0()
        .when_some(axes, |panel, axes| panel.anchor_scroll(Some(axes.anchor.clone())))
        .child(label("solver-mesh-revision", format!("미리보기 개정 {}", text(&report["revision_id"]))))
        .when_some(grid_extent(mesh), |pane, summary| pane.child(label("solver-mesh-coordinate-summary", summary)
            .p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x20344c))))
        .child(label("solver-mesh-estimate", format!("예상 격자점 {} · 예상 메모리 {}",
            shown(&report["estimated"]["estimated_grid_points"], "개"),
            shown(&report["estimated"]["estimated_memory_bytes"], "바이트"))))
        .child(label("solver-mesh-digest", format!("계산 격자 SHA-256 {}", text(&mesh["lines_sha256"]))))
        .child(div().flex().flex_wrap().gap_2().children(AXES.iter().enumerate().map(|(index, (_, title))| {
            named_control(format!("solver-preview-axis-{index}"), format!("{title}축"), 56 + index as isize)
                .when_some(axes, |button, axes| button.track_focus(&axes.handles[index]))
                .aria_selected(active == index).when(active == index, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.select_solver_mesh_axis(request, index, cx)))
        })));
    div().id(format!("solver-mesh-detail-{request}")).flex().flex_col().gap_2()
        .child(summary)
        .child(interval_panel)
        .child(table_with_spans("solver-mesh-axis", "선택 축 격자와 경계", &["측정 항목", "계산 값"], &[2, 3], data))
        .when(!rules.is_empty(), |pane| pane.child(local_mesh::render(request, rules, &report["model"]["included"], rule, cx)))
        .when(mesh["planar_clearances"].is_object(), |pane| pane.child(clearance::render(request, &mesh["planar_clearances"], gap, cx)))
}

/// @brief 계산 사례와 같은 순서로 들어 있는 급전 이름과 구간을 연결해 선택 항목으로 표시한다.
fn interval_controls(request: Uuid, report: &Value, intervals: &[Value], selected: Option<&Selection>, cx: &mut Context<Workspace>) -> Div
{
    let mut ports = rows(&report["model"]["included"]).iter().filter(|entry| entry["role"] == "port");
    let controls = intervals.iter().enumerate().map(|(index, interval)|
    {
        let axis = text(&interval["axis"]).to_uppercase();
        let title = match interval["kind"].as_str()
        {
            Some("minimum_cell") => format!("{axis}축 최소 셀"),
            Some("feed_gap") => ports.next().map_or_else(|| "급전 간극".to_owned(),
                |port| format!("{} · {} 급전 간극", text(&port["native_property"]), text(&port["name"]))),
            _ => text(&interval["kind"]).to_owned(),
        };
        let active = selected.filter(|selection| selection.index == index);
        let action = cx.listener(move |view, _: &(), window, cx|
        {
            view.select_solver_mesh_interval(request, index, window, cx);
        });
        named_control(format!("solver-preview-interval-{index}"), title.clone(), 59 + index as isize)
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
            .when_some(active, |button, selection| button.track_focus(&selection.focus)
                .bg(rgb(0xd9ece1)).aria_label(format!("{title} · 선택됨")))
            .on_click(cx.listener(move |view, _, window, cx|
            {
                view.select_solver_mesh_interval(request, index, window, cx);
            }))
    });
    div().flex().flex_wrap().gap_1().children(controls)
}

/// @brief 계산된 좌표와 실제 교차·포함 셀 수를 단위와 함께 읽을 수 있게 나타낸다.
fn interval_detail(interval: &Value) -> Div
{
    let items = [
        ("축", text(&interval["axis"]).to_uppercase()),
        ("시작 좌표", shown(&interval["bounds_mm"][0], "mm")),
        ("끝 좌표", shown(&interval["bounds_mm"][1], "mm")),
        ("구간 폭", shown(&interval["width_mm"], "mm")),
        ("구간과 겹치는 셀", shown(&interval["cells"], "개")),
        ("구간에 완전히 포함된 셀", shown(&interval["full_cells"], "개")),
        ("관련 설정", text(&interval["setting_path"]).to_owned()),
    ];
    let data = items.into_iter().enumerate().map(|(index, (label, value))|
        (format!("solver-mesh-interval-row-{index}"), vec![label.to_owned(), value])).collect();
    div().child(table_with_spans("solver-mesh-interval", "선택 계산 구간", &["구간 항목", "계산 값"], &[2, 3], data))
}

fn boundary(axis: &Value, side: usize) -> String
{
    let mode = text(&axis["boundary_modes"][side]);
    let position = shown(&axis["pml_inner_mm"][side], "mm");
    if let Some(cells) = axis["pml_cells"][side].as_u64().filter(|cells| *cells > 0)
    {
        return format!("{mode} · 안쪽 {position} · {cells}셀");
    }
    format!("{mode} · 위치 {position}")
}

/// @brief 기판 끝에서 경계 또는 PML 안쪽까지의 계산 여유를 읽는다.
fn boundary_clearance(axis: &Value, side: usize) -> String
{
    let value = shown(&axis["air_before_pml_mm"][side], "mm");
    if axis["pml_cells"][side].as_u64().is_some_and(|cells| cells > 0)
    {
        return format!("{value} · PML 안쪽까지");
    }
    value
}

fn range(value: &Value) -> Option<[f64; 2]>
{
    Some([value[0].as_f64()?, value[1].as_f64()?])
}

fn grid_strip(axis: &str, lines: Vec<f64>, model: Option<[f64; 2]>, highlighted: Option<[f64; 2]>,
    inner: Option<[f64; 2]>, pml: [Option<u64>; 2]) -> Div
{
    let ends = lines.first().copied().zip(lines.last().copied()).filter(|(start, stop)| start < stop);
    let Some((start, stop)) = ends else
    {
        return div().child(label("solver-mesh-lines-empty", "표시할 계산 격자선이 없습니다.".to_owned()));
    };
    let mut label_text = format!("{axis}축 · 격자선 {}개 · {start}에서 {stop} mm", lines.len());
    if let Some([low, high]) = highlighted
    {
        label_text.push_str(&format!(" · 선택 구간 {low}에서 {high} mm"));
    }
    div().flex().flex_col().gap_1()
        .child(label("solver-mesh-lines-caption", label_text.clone()))
        .child(label("solver-mesh-lines-legend", "연한 파랑은 기판 범위, 초록은 선택 구간, 주황색 선은 PML 안쪽 위치입니다.".to_owned()))
        .child(div().id("solver-mesh-lines").accessibility_id("solver-mesh-lines").role(Role::Image)
            .aria_label(label_text).w_full().h(px(52.)).border_1().border_color(rgb(0xd0d8e3))
            .child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                let left = bounds.left() + px(8.);
                let width = (bounds.size.width - px(16.)).max(px(1.));
                let x = |mm: f64| left + width * ((mm - start) / (stop - start)) as f32;
                let top = bounds.top() + px(8.);
                let height = (bounds.size.height - px(16.)).max(px(1.));
                let rect = |at, w| Bounds::new(point(at, top), size(w, height));
                if let Some([low, high]) = model
                {
                    window.paint_quad(fill(rect(x(low), (x(high) - x(low)).max(px(1.))), rgb(0xdceaf8)));
                }
                if let Some([low, high]) = highlighted
                {
                    window.paint_quad(fill(rect(x(low), (x(high) - x(low)).max(px(2.))), rgb(0x5d9876)));
                }
                for &position in &lines
                {
                    window.paint_quad(fill(rect(x(position), px(1.)), rgb(0x8291a3)));
                }
                if let Some(positions) = inner
                {
                    for (position, cells) in positions.into_iter().zip(pml)
                    {
                        if cells.is_some_and(|cells| cells > 0)
                        {
                            window.paint_quad(fill(rect(x(position), px(2.)), rgb(0xc06a19)));
                        }
                    }
                }
            }).size_full()))
}

impl Workspace
{
    /// @brief 입력이 고정된 미리보기를 배경에서 계산하고 같은 선택인 경우에만 표시한다.
    pub(super) fn start_solver_mesh_preview(&mut self, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        if self.project.head() != revision || self.project.saved_revision() != revision
            || matches!(view.preview, Some(MeshPreview::Running(_)))
        {
            return;
        }
        let prepared = match self.project.desktop_prepare_solver_preview(revision, condition)
        {
            Ok(prepared) => prepared,
            Err(error) =>
            {
                view.preview = Some(MeshPreview::Failed(error.to_string()));
                cx.notify();
                return;
            }
        };
        let request = Uuid::new_v4();
        let project = self.project.id();
        view.preview = Some(MeshPreview::Running(request));
        cx.spawn(async move |entity, cx| {
            let report = cx.background_executor().spawn(async move { prepared.compute() }).await;
            let _ = entity.update(cx, |workspace, cx| {
                let Some(view) = &mut workspace.conditions else { return; };
                if workspace.project.id() != project || workspace.project.saved_revision() != revision || view.selected != Some(condition)
                    || !matches!(&view.preview, Some(MeshPreview::Running(current)) if *current == request)
                {
                    return;
                }
                view.preview = Some(MeshPreview::Ready
                {
                    request, condition, report, axis: 0, interval: None, gap: None, rule: None,
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn select_solver_mesh_axis(&mut self, source: Uuid, index: usize, cx: &mut Context<Self>)
    {
        if let Some(MeshPreview::Ready { axis, interval, .. }) = self.current_solver_mesh(source)
        {
            if *axis != index
            {
                *axis = index;
                *interval = None;
                cx.notify();
            }
        }
    }
}
