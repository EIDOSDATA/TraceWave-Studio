//! @brief 실제 단면과 선택 표본을 나란히 놓고 좁은 창에서는 수치 영역을 아래로 내린다.

use super::{AXIS_NAMES, FieldView, IN_PLANE_AXES, PlaneImage, Workspace, geometry::heat};
use crate::result_view::status;
use gpui::{ClickEvent, Context, Div, KeyDownEvent, Role, canvas, div, prelude::*, px, rgb};
use std::rc::Rc;

const RAMP_STEPS: usize = 24;

/// @brief 범위 도구와 도크를 제외한 본문에서 축과 전체 번호를 읽을 수 있는 높이를 남긴다.
pub(super) fn heatmap_height(viewport: gpui::Pixels) -> gpui::Pixels
{
    (viewport - px(76.)).clamp(px(86.), px(266.))
}

/// @brief 확대된 글자에서도 두 열과 간격이 들어갈 때만 수치를 옆에 유지한다.
pub(super) fn compact_columns(size: gpui::Size<gpui::Pixels>) -> bool
{
    size.height < px(460.) && size.width >= px(660.)
}

/// @brief 경고 행이 늘거나 줄었을 때 실제 표시에 영향을 주는 높이와 열 배치 변경만 다시 그린다.
pub(super) fn layout_changed(previous: gpui::Size<gpui::Pixels>, current: gpui::Size<gpui::Pixels>) -> bool
{
    heatmap_height(previous.height) != heatmap_height(current.height)
        || compact_columns(previous) != compact_columns(current)
}

/// @brief 단위 변환에서 생긴 끝자리 오차만 표시에서 줄인다. 근접 표본이 같아 보이면 원래 자릿수를 유지한다.
pub(super) fn millimeters(axis: &[f64], index: usize) -> String
{
    let value = axis[index];
    let number = format!("{value:.12}");
    let rounded = number.parse::<f64>().unwrap_or(value);
    let distinct = |neighbor: &f64| format!("{neighbor:.12}") != number;
    if (rounded - value).abs() <= 2. * f64::EPSILON * value.abs()
        && index.checked_sub(1).and_then(|i| axis.get(i)).is_none_or(distinct)
        && axis.get(index + 1).is_none_or(distinct)
    {
        rounded.to_string()
    }
    else
    {
        value.to_string()
    }
}

impl FieldView
{
    /// @brief 필드가 없거나 봉인 검증에 실패한 경우 수치와 그리기 영역을 제거한다.
    pub(in crate::result_view) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2();
        if self.description["status"] == "unavailable"
        {
            let state = div().id("field-state").accessibility_id("field-state").role(Role::Status)
                .aria_label("내부 전기장·자기장 미기록").flex().flex_col().gap_1().p_3()
                .bg(rgb(0xf4f7fb)).border_1().border_color(rgb(0xd5deea))
                .focus(|style| style.border_color(rgb(0x1464ce)))
                .child("내부 전기장·자기장 미기록")
                .child(status("field-state-source", "선택한 결과의 기록 설정과 원본 개정을 확인하십시오.".to_owned()));
            return panel.child(self.chart_focus.track(state));
        }
        if self.components().next().is_some()
        {
            panel = panel.child(self.selectors(cx));
        }
        if let Some(error) = &self.error
        {
            let alert = div().id("field-error").accessibility_id("field-error").role(Role::Alert)
                .aria_label(error.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                .border_1().border_color(rgb(0xffefed)).focus(|style| style.border_color(rgb(0x91251e)))
                .child(error.clone());
            return panel.child(self.chart_focus.track(alert));
        }
        let (Some(image), Some((monitor, component))) = (&self.image, self.components().nth(self.component)) else
        {
            return panel;
        };
        let name = component["label"].as_str().unwrap_or("성분 미정");
        let unit = match monitor["unit"].as_str()
        {
            Some("V*s/m") => "V·s·m⁻¹",
            Some("A*s/m") => "A·s·m⁻¹",
            Some(unit) => unit,
            None => "단위 미정",
        };
        let axis = AXIS_NAMES[self.normal];
        let count = self.plane_count();
        let title = format!("{name} · {axis} {} mm · 단면 {}번 · 총 {count}개", image.position_mm, self.plane + 1);
        let [u_axis, v_axis] = IN_PLANE_AXES[self.normal].map(str::to_ascii_uppercase);
        let columns = image.u.len();
        let rows = image.v.len();
        let extent = format!("{u_axis} {}…{} mm · {v_axis} {}…{} mm",
            millimeters(&image.u, 0), millimeters(&image.u, columns - 1),
            millimeters(&image.v, 0), millimeters(&image.v, rows - 1));
        let coordinate = format!("{u_axis} {} mm · {v_axis} {} mm · 표본 {}번 · 총 {}개",
            millimeters(&image.u, self.marker % columns), millimeters(&image.v, self.marker / columns),
            self.marker + 1, image.samples.len());
        let point = image.samples[self.marker];
        let value = match point.complex
        {
            Some([real, imaginary]) => format!("{real:.8e} {imaginary:+.8e}j {unit}"),
            None => "유한한 복소 표본 미기록".to_owned(),
        };
        let phase = point.phase.map_or_else(|| "위상 미정".to_owned(), |degree| format!("위상 {degree:.8}°"));
        let magnitude = point.magnitude.map_or_else(|| "크기 미정".to_owned(), |size| format!("크기 {size:.8e} {unit}"));
        let frequency = format!("기록 {:.9} GHz · {columns}×{rows} 표본 · 격자 간격 1칸", image.frequency_hz / 1e9);
        let selected = image.selected_range(&u_axis, &v_axis);
        let original = image.original_number(self.marker);
        let caption = format!("{title} · {selected} · {frequency} · {extent} · 선택 {coordinate} · {original} · {value} · {magnitude} · {phase}");
        let viewport = self.viewport.clone();
        let size = viewport.bounds().size;
        let compact = compact_columns(size);
        let graph = div().flex_1().min_w(px(244.)).max_w_full().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().justify_between().items_center().gap_x_2()
                .child(status("field-axis-directions", format!("오른쪽 +{u_axis} · 위쪽 +{v_axis}"))
                    .when(compact, |item| item.text_xs()))
                .child(status("field-original-number", original).text_color(rgb(0x1157b3))
                    .when(compact, |item| item.text_xs())))
            .child(self.heatmap(image.clone(), caption, cx))
            .child(status("field-extent", extent))
            .when(compact, |column| column
                .child(selection_label("field-roi-selected", selected.clone()))
                .child(status("field-frequency", frequency.clone())))
            .child(self.marker_entry(cx))
            .on_children_prepainted(move |_, window, _|
            {
                // 범위 안내가 차지한 높이는 본문을 배치한 다음에만 알 수 있다.
                if layout_changed(size, viewport.bounds().size)
                {
                    window.on_next_frame(|window, _| window.refresh());
                }
            });
        let sample = div().id("field-marker-area").accessibility_id("field-marker-area")
            .role(Role::Group).aria_label("기록한 필드 표본")
            .w(px(214.)).max_w_full().flex_none().flex().flex_col().gap_1().p_2()
            .bg(rgb(0xf4f7fb)).border_1().border_color(rgb(0xd5deea))
            .when(compact, |pane| pane.w(px(354.)).gap_0().px_1().py_0().line_height(gpui::rems(1.)))
            .when(!compact, |pane| pane
                .child(selection_label("field-roi-selected", selected))
                .child(status("field-frequency", frequency)))
            .child(legend(image, unit, compact))
            .child(selection_label("field-marker-coordinates", coordinate).when(compact, |item| item.text_xs()))
            .child(status("field-marker-value", value).when(compact, |item| item.text_xs()))
            .child(status("field-marker-magnitude", magnitude).when(compact, |item| item.text_xs()))
            .child(status("field-marker-phase", phase).when(compact, |item| item.text_xs()))
            .when(image.samples.len() > 1, |sample| sample.child(self.marker_steps(image.samples.len(), cx)));
        panel.child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                .child(status("field-plane", title))
                .when(count > 1, |row| row.child(self.plane_steps(count, cx))))
            .child(self.chart_focus.track_input_section(
                div().id(format!("field-figure-area-{}", self.slice_request)).w_full().flex().flex_wrap().items_start().gap_3()
                    .child(graph).child(sample)))
            .child(self.plane_controls(image, cx).id(format!("field-plane-controls-{}", self.slice_request)))
    }

    /// @brief 그림을 누른 후에도 같은 표본에서 방향키로 계속 이동할 수 있게 한다.
    fn heatmap(&self, image: Rc<PlaneImage>, caption: String, cx: &mut Context<Workspace>) -> Div
    {
        let original = image.clone();
        let bounds_slot = self.bounds.clone();
        let outline = self.projection.outline();
        let marker = self.marker;
        let graph = div().id("field-heatmap").accessibility_id("field-heatmap")
            .role(Role::Image).aria_label(caption).w_full().h(heatmap_height(self.viewport.bounds().size.height)).bg(rgb(0xf8fafc))
            .border_1().border_color(rgb(0xd0d8e3)).focus(|style| style.border_color(rgb(0x1464ce)))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.modifiers.modified()
                {
                    return;
                }
                let key = event.keystroke.key.as_str();
                if key == "m"
                {
                    if let Some(focus) = workspace.update_results(|view, _| super::maximum::select(view, &original)).flatten()
                    {
                        focus.focus(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
                else if key.len() == 1 && key.as_bytes()[0].is_ascii_digit()
                {
                    if let Some(focus) = workspace.update_results(|view, _| view.field.jump.begin(key, cx)).flatten()
                    {
                        focus.focus(window, cx);
                        cx.notify();
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }
                else if workspace.update_results(|view, _| view.field.move_marker(key)) == Some(true)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|workspace, event: &ClickEvent, window, cx|
            {
                if let ClickEvent::Mouse(event) = event
                {
                    if let Some(focus) = workspace.update_results(|view, _|
                    {
                        let field = &mut view.field;
                        if let (Some(plane), Some(bounds)) = (&field.image, field.bounds.get())
                            && let Some(index) = plane.pick(bounds, event.up.position)
                        {
                            field.set_marker(index);
                        }
                        field.chart_focus.handle()
                    })
                    {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }))
            .child(canvas(move |bounds, _, _| bounds_slot.set(Some(bounds)), move |bounds, _, window, _|
            {
                image.paint(window, bounds, marker, outline.as_deref());
            }).size_full());
        div().child(graph.track_focus(&self.chart_focus.handle()))
    }
}

/// @brief 축별 수치와 단위, 표본 번호를 함께 줄바꿈하고 접근성 이름은 한 문장으로 유지한다.
fn selection_label(id: &'static str, text: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Label).aria_label(text.clone()).aria_value(text.clone())
        .flex().flex_wrap().gap_x_2().text_sm().text_color(rgb(0x1157b3))
        .children(text.split(" · ").map(|part| div().flex_none().max_w_full().child(part.to_owned())))
}

/// @brief 정규화한 색 눈금과 실제 단면의 최대 크기를 분리하고 결측 표본의 의미를 알린다.
fn legend(image: &PlaneImage, unit: &str, compact: bool) -> Div
{
    let maximum = image.peak.map(|peak| peak.magnitude);
    let title = match maximum
    {
        Some(peak) if image.is_subset() => format!("표시 영역 크기 축 0 … {peak:.8e} {unit}"),
        Some(peak) => format!("단면 크기 축 0 … {peak:.8e} {unit}"),
        None => "표시 영역에 유한한 크기 미기록".to_owned(),
    };
    div().flex().flex_col().gap_1().when(compact, |column| column.gap_0())
        .child(status("field-scale", title).when(compact, |item| item.text_xs()))
        .when(maximum.is_some_and(|peak| peak > 0.), |column|
        {
            column.child(div().flex().items_center().gap_2()
                .child(status("field-scale-ratio", "상대 크기".to_owned()).text_xs())
                .child(status("field-scale-minimum", "0".to_owned()))
                .child(div().flex().flex_1().h(px(8.)).children((0..RAMP_STEPS)
                    .map(|index| div().flex_1().bg(heat(index as f64 / (RAMP_STEPS - 1) as f64)))))
                .child(status("field-scale-maximum", "1".to_owned())))
        })
        .when(image.samples.iter().any(|sample| sample.magnitude.is_none()), |column|
        {
            column.child(status("field-scale-missing", "회색 · 유한한 값 미기록".to_owned()))
        })
}
