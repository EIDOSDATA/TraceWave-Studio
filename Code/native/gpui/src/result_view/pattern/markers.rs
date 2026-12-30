//! @brief 절단면 네 방향의 정규화 진폭과 원래 dB 또는 dBi를 같은 θ 표본으로 표시한다.

use super::PatternView;
use crate::result_view::{status, workbench::command};
use crate::workspace::{Workspace, control};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, rgb};
use tracewave_core::{RadiationPattern, RadiationSample};

const DIRECTIONS: [(&str, &str); 4] = [
    ("radiation-cut-primary", "선택"),
    ("radiation-cut-comparison", "직교"),
    ("radiation-cut-opposite", "선택 반대"),
    ("radiation-cut-comparison-opposite", "직교 반대"),
];

impl PatternView
{
    /// @brief θ의 처음과 끝에서 사라진 단추를 대신해 반대쪽 단추로 초점을 이동한다.
    pub(super) fn markers(
        &self, pattern: &RadiationPattern, theta: usize, indices: [Option<usize>; 4], cx: &mut Context<Workspace>,
    ) -> Div
    {
        let request = self.request;
        let count = pattern.theta_deg.len();
        let angle = pattern.theta_deg[theta];
        let tools = div().flex().flex_wrap().items_center().gap_2()
            .child(status("radiation-cut-marker", format!("기록 θ {angle}° · 표본 {}번 · 총 {count}개", theta + 1)))
            .when(theta > 0, |line|
            {
                let button = control("radiation-cut-theta-prev", "이전 θ 표본", 54);
                line.child(self.previous_theta.track(command(button, cx, move |view, _|
                {
                    if !view.pattern.accepts(view.tab, request)
                    {
                        return None;
                    }
                    let [theta, phi] = view.radiation.direction();
                    let previous = theta.saturating_sub(1);
                    view.radiation.select_direction(previous, phi);
                    (previous == 0).then(|| view.pattern.next_theta.handle())
                })))
            })
            .when(theta + 1 < count, |line|
            {
                let button = control("radiation-cut-theta-next", "다음 θ 표본", 55);
                line.child(self.next_theta.track(command(button, cx, move |view, _|
                {
                    if !view.pattern.accepts(view.tab, request)
                    {
                        return None;
                    }
                    let [theta, phi] = view.radiation.direction();
                    let next = (theta + 1).min(count - 1);
                    view.radiation.select_direction(next, phi);
                    (next + 1 == count).then(|| view.pattern.previous_theta.handle())
                })))
            });
        self.marker_focus.track(div().id("radiation-cut-marker-area").accessibility_id("radiation-cut-marker-area")
            .role(Role::Group).aria_label(format!("기록한 방사 방향의 각도와 값 · θ {angle}°"))
            .border_1().border_color(rgb(0xffffff)).focus(|style| style.border_color(rgb(0x1464ce)))
            .min_w_0().flex().flex_col().gap_2().child(tools)
            .child(direction_table(pattern, theta, indices, self.show_surface)))
    }
}

/// @brief 2D는 네 방향을 각각 표시하고 3D는 선택한 표본 하나를 표시한다.
fn direction_table(pattern: &RadiationPattern, theta: usize, indices: [Option<usize>; 4], surface: bool) -> Stateful<Div>
{
    let count = if surface
    {
        1
    }
    else
    {
        DIRECTIONS.len()
    };
    let headers = ["방향", "기록 φ · 정규화 진폭 · 관측값"];
    let header = div().id("radiation-cut-directions-header").role(Role::Row).aria_row_index(0)
        .grid().grid_cols(5).gap_2().px_2().py_1().bg(rgb(0xe8edf4))
        .children(headers.into_iter().enumerate().map(|(index, name)|
        {
            div().id(format!("radiation-cut-heading-{index}")).role(Role::ColumnHeader)
                .aria_column_index(index).aria_label(name).col_span([1, 4][index]).child(name)
        }));
    div().id("radiation-cut-directions").accessibility_id("radiation-cut-directions").role(Role::Table)
        .aria_label("기록 방향의 표본").aria_column_count(2).aria_row_count(count + 1)
        .text_sm().border_1().border_color(rgb(0xd5deea)).child(header)
        .children(DIRECTIONS.into_iter().take(count).enumerate().map(|(position, (id, title))|
        {
            let value = match indices[position]
            {
                Some(index) => sample_text(pattern.phi_deg[index], pattern.sample(theta, index), pattern.peak_dbi),
                None => "미기록".to_owned(),
            };
            div().id(format!("{id}-row")).role(Role::Row).aria_row_index(position + 1)
                .grid().grid_cols(5).gap_2().px_2().py_1().when(position % 2 == 1, |row| row.bg(rgb(0xf4f7fb)))
                .child(div().id(format!("{id}-direction")).role(Role::Cell).aria_column_index(0).aria_label(title).child(title))
                .child(status(id, value.clone()).role(Role::Cell).aria_column_index(1).aria_label(value).col_span(4))
        }))
}

/// @brief 실제 0과 미기록을 구별하고 표시 반경 아래의 값도 원래 정밀도로 읽는다.
pub(super) fn sample_text(angle: f64, sample: Option<RadiationSample>, peak: Option<f64>) -> String
{
    let Some(sample) = sample else
    {
        return format!("φ {angle}° · 미기록");
    };
    let unit = if peak.is_some()
    {
        "dBi"
    }
    else
    {
        "dB"
    };
    let decibels = sample.decibels.map_or_else(|| "−∞".to_owned(), |value| format!("{value:.8}"));
    let amplitude = crate::result_view::network::scalar(sample.normalized_amplitude);
    format!("φ {angle}° · 진폭 {amplitude} · {decibels} {unit}")
}
