//! @brief 같은 단위의 S11만 한 축에 표시하고 복소 표본과 전력 수지를 서로 다른 표로 읽는다.

use super::*;
use crate::result_view::network::magnitude_plot;
use gpui::px;

/// @brief Z 원문을 임의로 반사계수로 바꾸지 않고 미기록점과 유한하지 않은 dB는 선에서 뺀다.
fn magnitude(sample: &Value, kind: &str) -> Option<f64>
{
    if kind != "S" || sample["status"] != "valid"
    {
        return None;
    }
    sample["magnitude_db"].as_f64().filter(|value| value.is_finite())
}

impl Stored
{
    /// @brief 실제 화면에 표시한 쪽과 같은 주파수 축, 원문 종류, 표본 수를 알려 준다.
    pub(super) fn chart(&self, focus: &FocusHandle) -> Div
    {
        let kind = show(&self.basis["source_kind"]);
        let samples = array(&self.result.page["samples"]);
        let load = array(&self.load.page["samples"]);
        let points = samples.iter().enumerate().filter_map(|(index, row)|
        {
            Some(ComparisonPoint
            {
                frequency_hz: row["frequency_hz"].as_f64()?,
                magnitude: [magnitude(&load[index], kind), magnitude(row, "S")],
            })
        }).collect::<Vec<_>>();
        let labels = [(kind == "S").then_some("부하 S11"), Some("결합 S11")];
        let scope = if kind == "S"
        {
            "현재 쪽의 S11 크기 · 미기록 구간 보간 없음"
        }
        else
        {
            "현재 쪽의 결합 S11 크기 · 원래 부하 Z는 아래 표에 Ω로 표시합니다."
        };
        div().min_w_0().flex().flex_col().gap_1()
            .child(status("matching-result-plot-scope", scope.to_owned()))
            .child(magnitude_plot(&points, "dB", labels,
                ["comparison-plot-state", "comparison-plot-range", "comparison-traces"], Some(focus)))
    }

    /// @brief 복소 표와 전력 표의 주파수를 중복 표기해 같은 행을 독립적으로 식별한다.
    pub(super) fn tables(&self) -> Div
    {
        let loads = array(&self.load.page["samples"]);
        let kind = if self.basis["source_kind"] == "S" { "부하 S11" } else { "원래 부하 Z (Ω)" };
        let samples = array(&self.result.page["samples"]);
        let diagnostics = array(&self.diagnostics["diagnostics"]);
        let complex = samples.iter().enumerate().map(|(i, result)|
        {
            (format!("matching-coupled-sample-{i}"), vec![
                hz(&result["frequency_hz"]), ri(&loads[i]), ri(result), sample_state(&result["status"]).to_owned(),
            ])
        }).collect();
        let power = samples.iter().enumerate().map(|(i, result)| power_row(i, result, &diagnostics[i]));
        let headings = ["주파수", "표본 Z0", "부하 수용", "반사", "회로 소산", "전력 상태"];
        let header = div().id("matching-power-heading").role(Role::Row).aria_row_index(0)
            .grid().grid_cols(6).gap_1().p_1().bg(rgb(0xe8edf4))
            .children(headings.into_iter().enumerate().map(|(column, title)|
            {
                div().id(format!("matching-power-heading-{column}")).role(Role::ColumnHeader)
                    .aria_column_index(column).aria_label(title).child(title)
            }));
        div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(table_with_spans("matching-coupled-samples", "원래 부하와 결합 복소값",
                &["주파수", kind, "결합 S11", "상태"], &[2, 4, 4, 2], complex))
            .child(section_title("전력 수지 · 단위 입사 전력"))
            .child(div().id("matching-power-samples").accessibility_id("matching-power-samples").role(Role::Table)
                .aria_label("표본별 기준 임피던스와 전력 수지").aria_row_count(samples.len() + 1).aria_column_count(6)
                .text_size(px(12.)).border_1().border_color(rgb(0xd5deea)).child(header).children(power))
    }
}

/// @brief 복소값은 기록됐지만 전력 수지가 미평가인 표본을 원문 미기록과 구분한다.
fn power_row(index: usize, sample: &Value, diagnostic: &Value) -> gpui::Stateful<Div>
{
    let budget = &diagnostic["power_budget"];
    let state = if sample["status"] != "valid"
    {
        sample_state(&sample["status"])
    }
    else if budget["status"] == "valid"
    {
        "평가"
    }
    else
    {
        "미평가"
    };
    let items = [
        (format!("matching-power-frequency-{index}"), hz(&sample["frequency_hz"])),
        (format!("matching-sample-impedance-{index}"), impedance(&sample["z0_ohm"][0])),
        (format!("matching-coupled-sample-{index}-4"), percent(&budget["after_load_fraction"])),
        (format!("matching-coupled-sample-{index}-5"), percent(&budget["after_reflected_fraction"])),
        (format!("matching-coupled-sample-{index}-6"), percent(&budget["ideal_circuit_loss_fraction"])),
        (format!("matching-power-state-{index}"), state.to_owned()),
    ];
    div().id(format!("matching-power-sample-{index}")).role(Role::Row)
        .aria_row_index(index + 1).grid().grid_cols(6).gap_1().p_1()
        .when(index % 2 == 1, |row| row.bg(rgb(0xf4f6f9)))
        .children(items.into_iter().enumerate().map(|(column, (id, value))|
        {
            div().id(id.clone()).accessibility_id(id).role(Role::Cell)
                .aria_column_index(column).aria_label(value.clone()).child(value)
        }))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief Z의 dB 수치와 계산 불가 표본은 S11의 유효 곡선으로 표시하지 않는다.
    #[test]
    fn only_recorded_scattering_parameters_can_share_the_axis()
    {
        let mut sample = json!({"status":"valid","magnitude_db":-6.0});
        assert_eq!(magnitude(&sample, "S"), Some(-6.0));
        assert_eq!(magnitude(&sample, "Z"), None);
        sample["status"] = json!("singular");
        assert_eq!(magnitude(&sample, "S"), None);
        sample["status"] = json!("missing");
        assert_eq!(magnitude(&sample, "S"), None);
    }
}
