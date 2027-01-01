//! @brief 메시 그림 옆의 국부 특징과 현재 입력에 한정한 오른쪽 속성 요약을 구성한다.

use super::{cell_count, label, output_review, rows, section_title, shown, text};
use gpui::{Div, FontWeight, Stateful, div, prelude::*, px, rgb};
use serde_json::Value;

const INK: u32 = 0x20344c;
const DIVIDER: u32 = 0xd5deea;

/// @brief 보고서의 상세 표와 동일한 단위를 유지하며 작은 속성 패널에 표시한다.
fn value(id: &'static str, caption: String) -> Stateful<Div>
{
    label(id, caption).text_size(px(13.)).line_height(px(19.)).text_color(rgb(INK))
}

/// @brief 읽기 전용 구분 제목을 키보드 명령과 구별한다.
fn heading(title: &'static str) -> Stateful<Div>
{
    section_title(title).text_size(px(13.)).line_height(px(19.)).font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(INK)).bg(rgb(0xf1f5fa)).border_b_1().border_color(rgb(DIVIDER)).px_2().py_1()
}

/// @brief 계산에 실제 포함된 유전체의 위아래 좌표만 두께로 사용한다.
fn minimum_dielectric(report: &Value) -> Option<f64>
{
    rows(&report["model"]["included"]).iter().filter(|row| row["role"] == "dielectric")
        .flat_map(|row| rows(&row["primitives"])).filter_map(|row|
        {
            let z = &row["bounds_mm"][2];
            let thickness = z[1].as_f64()? - z[0].as_f64()?;
            (thickness > 0.).then_some(thickness)
        }).min_by(f64::total_cmp)
}

/// @brief 급전 간극은 코어의 계산 구간 순서를 유지하며 원호 선폭과 곡선 오차를 혼동하지 않는다.
pub(super) fn local_features(report: &Value, mut gap: impl FnMut(usize, usize, &str, String) -> Div) -> Div
{
    let mesh = &report["mesh"];
    let intervals = rows(&mesh["interval_report"]["intervals"]);
    let tolerance = shown(&report["settings"]["curve_tolerance_mm"], "mm");
    let thickness = minimum_dielectric(report).map_or_else(|| "미정".to_owned(), |mm| format!("{mm:.6} mm"));
    let mut panel = div().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(DIVIDER))
        .child(heading("국부 특징"))
        .child(value("solver-review-mesh-curve", format!("곡선 근사 허용오차 {tolerance}")))
        .child(value("solver-review-dielectric", format!("최소 유전체 두께 {thickness}")));
    let mut ports = rows(&report["model"]["included"]).iter().filter(|entry| entry["role"] == "port");
    for (number, (index, interval)) in intervals.iter().enumerate().filter(|(_, row)| row["kind"] == "feed_gap").enumerate()
    {
        let width = shown(&interval["width_mm"], "mm");
        let axis = text(&interval["axis"]).to_uppercase();
        let cells = shown(&interval["cells"], "");
        let name = ports.next().map(|port| text(&port["name"])).unwrap_or_default();
        let metrics = format!("{width} · {axis}축 · 겹치는 셀 {cells}개");
        panel = panel.child(gap(number, index, name, metrics));
    }
    panel
}

/// @brief 계획의 전체 시간 상한을 급전별 제한 및 실제 측정 시간과 분리한다.
fn time_limit(estimate: &Value) -> Stateful<Div>
{
    let limit = shown(&estimate["plan_wall_limit_seconds"], "초");
    let id = "solver-review-mesh-limit";
    if let Some(status) = output_review::time_overrun(estimate)
    {
        return value(id, format!("상한 {limit} · {status}")).px_1().py_1()
            .border_1().border_color(rgb(0xf1cb86)).bg(rgb(0xfff8e8)).text_color(rgb(0x804800));
    }
    value(id, format!("실행 상한 {limit}"))
}

/// @brief 입력 검사에 성공한 현재 개정의 자원만 요약하며 과거 실행이나 수렴 판정을 연결하지 않는다.
pub(in crate::workspace::solver_conditions) fn features(report: &Value) -> Div
{
    let mesh = &report["mesh"];
    let estimate = &report["execution_estimate"];
    let revision = text(&report["revision_id"]);
    let z = rows(&mesh["lines_mm"]["z"]).len();
    let cells = cell_count(mesh);
    let memory = shown(&estimate["memory_bytes"], "바이트");
    let time = output_review::time_range(estimate);
    let basis = super::resource_basis(report);
    div().min_w_0().flex().flex_col().gap_1().p_2()
        .child(section_title("메시 검토").text_sm().font_weight(FontWeight::SEMIBOLD).pb_1())
        .child(heading("표시"))
        .child(value("solver-review-mesh-revision", format!("입력 개정 {revision}")))
        .child(value("solver-review-mesh-plane", "XY 평면 · 계산 격자".to_owned()))
        .child(value("solver-review-mesh-z", format!("Z축 격자선 {z}개")))
        .child(heading("자원 추정"))
        .child(value("solver-review-mesh-cells", format!("셀 {cells}")))
        .child(value("solver-review-mesh-memory", format!("메모리 {memory}")))
        .child(value("solver-review-mesh-time", format!("예상 시간 {time}")))
        .child(time_limit(estimate))
        .child(heading("검증"))
        .child(value("solver-review-mesh-basis", basis.to_owned()))
        .child(value("solver-review-mesh-convergence", "수렴 미평가".to_owned()).text_color(rgb(0x804800)))
}

#[cfg(test)]
mod tests
{
    use super::{cell_count, minimum_dielectric};
    use serde_json::json;

    /// @brief 실행 전 추정 근거가 없으면 자원 사용량을 단정하지 않는다.
    #[test]
    fn resources_describe_the_estimate_only_for_the_reported_kind()
    {
        use super::super::resource_basis;
        let report = json!({"estimated":{"kind":"initial_estimate_not_measured"}});
        assert_eq!(resource_basis(&report), "현재 입력 기준 · 실행 전 추정");
        assert_eq!(resource_basis(&json!({})), "자원 추정 근거 미정");
        assert_eq!(resource_basis(&json!({"estimated":{"kind":"unknown"}})), "자원 추정 근거 미정");
    }

    /// @brief 격자선 수와 셀 수를 구분하고, 빠진 축을 셀 0개로 잘못 표시하지 않는다.
    #[test]
    fn cells_use_intervals_on_all_three_axes()
    {
        let mut mesh = json!({"lines_mm":{"x":[0., 1., 3.], "y":[0., 1., 2., 4.], "z":[0., 1.]}});
        assert_eq!(cell_count(&mesh), "6개");
        mesh["lines_mm"]["z"] = json!([0.]);
        assert_eq!(cell_count(&mesh), "미정");
        assert_eq!(cell_count(&json!({})), "미정");
    }

    /// @brief 얇은 도체나 제외된 층, 두께 없는 항목이 최소 유전체 두께를 대신하지 않는다.
    #[test]
    fn thickness_uses_only_included_dielectrics()
    {
        let mut report = json!({"model":{"included":[
            {"role":"conductor", "primitives":[{"bounds_mm":[[], [], [0, 0.035]]}]},
            {"role":"dielectric", "primitives":[{"bounds_mm":[[], [], [2, 2]]}]}
        ], "excluded":[{"role":"dielectric", "primitives":[{"bounds_mm":[[], [], [0, 0.1]]}]}]}});
        assert_eq!(minimum_dielectric(&report), None);
        report["model"]["included"][1]["primitives"] = json!([
            {"bounds_mm":[[], [], [-1, 0]]}, {"bounds_mm":[[], [], [2, 2.5]]}
        ]);
        assert_eq!(minimum_dielectric(&report), Some(0.5));
    }
}
