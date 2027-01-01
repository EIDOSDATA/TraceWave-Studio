//! @brief 물리 저항·정규화 임피던스와 설계·결과·실물 기준을 각각 다른 행으로 대조한다.

use super::{
    PortResultReference, SourcesView, Value, band, input_status, label, quantity_value, rows, samples::impedance, text,
};
use gpui::{Div, Role, Stateful, div, prelude::*, px, rgb};

const TITLES: [&str; 4] = ["구분", "기록 값", "출처", "상태"];
// 기준면 원문과 대역 상태가 길어지는 두 열에 여유를 두고 표 머리글과 같은 비율을 유지한다.
const WEIGHTS: [f32; 4] = [22., 27., 21., 30.];

/// @brief 빈 문자열 두 개는 동일 기준으로 판정하지 않고 실제 원문이 있는 경우만 비교한다.
pub(super) fn plane_state(left: &Value, right: &Value) -> &'static str
{
    let left = left.as_str().filter(|item| !item.trim().is_empty());
    let right = right.as_str().filter(|item| !item.trim().is_empty());
    match (left, right)
    {
        (Some(a), Some(b)) if a == b => "기준면 원문 동일",
        (Some(_), Some(_)) => "기준면 원문 다름",
        _ => "기준면 비교 미정",
    }
}

/// @brief 각 행의 기존 접근성 식별자를 유지하고 작은 창에서는 제목과 수치를 줄 단위로 묶는다.
fn row(index: usize, id: &'static str, summary: String, cells: [String; 4]) -> Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Row).aria_row_index(index).aria_label(summary.clone()).aria_value(summary)
        .w_full().min_w_0().px_1().py(px(1.)).flex().flex_wrap().gap_1()
        .border_b_1().border_color(rgb(0xd5deea))
        .when(index % 2 == 0, |line| line.bg(rgb(0xf5f8fc)))
        .children(cells.into_iter().enumerate().map(|(column, value)|
        {
            let key = format!("{id}-{column}");
            div().id(key.clone()).accessibility_id(key).role(Role::Cell).aria_column_index(column)
                .aria_label(format!("{} · {value}", TITLES[column])).flex_basis(px(0.)).flex_grow(WEIGHTS[column]).min_w(px(145.)).child(value)
        }))
}

impl SourcesView
{
    /// @brief 같은 결과에서 확인한 첫 표본과 직접 선택한 주파수를 구별한다.
    pub(super) fn table(&self, port: &Value, result: PortResultReference<'_>) -> (Stateful<Div>, Div)
    {
        let resistance = quantity_value(port, "resistance");
        let state = input_status(port, "resistance");
        let caption = if resistance == state
        {
            resistance.clone()
        }
        else
        {
            format!("{resistance} · {state}")
        };
        let refs = rows(&port["sources"]["resistance"]);
        let source = refs.first().and_then(Value::as_str).unwrap_or("출처 미지정");
        let design = text(&port["reference_plane"]);
        let mut output = div().w_full().min_w_0().flex().flex_col().gap_1();
        let mut plane = Value::Null;
        let mut origin = "결과 미선택";
        let mut normalization = "미정".to_owned();
        let mut point = "표본 미선택".to_owned();
        let mut matched = false;
        match result
        {
            PortResultReference::NoResult =>
            {
                output = output.child(label("port-result-z0-state", "결과에서 별도 선택 · 미정".to_owned()));
            }
            PortResultReference::Unmatched =>
            {
                origin = "일치하는 급전 없음";
                output = output.child(label("port-result-z0-state", "선택 결과에 이 급전의 고유 ID가 없습니다.".to_owned()));
            }
            PortResultReference::Matching { result, plane: stored, z0, frequency, variable, revision_title } =>
            {
                if let Some(reading) = &self.result
                {
                    match &reading.verified
                    {
                        Ok(checked) =>
                        {
                            matched = true;
                            plane = stored.clone();
                            origin = match result["source"]["kind"].as_str()
                            {
                                Some("solver") => "완료 해석",
                                Some("network") => "등록 자료",
                                _ => "선택 결과",
                            };
                            let index = checked.port_index;
                            let conditions = &checked.conditions;
                            let first = frequency.as_f64().map_or("첫 표본".to_owned(), |hz| format!("첫 표본 {hz} Hz"));
                            normalization = impedance(&checked.sample["z0_ohm"][index]);
                            if let Some(hz) = checked.sample["frequency_hz"].as_f64()
                            {
                                let status = band::position(port, hz).label();
                                point = format!("표본 {hz} Hz\n{status}");
                            }
                            output = output
                                .child(label("port-result-z0-sample", format!("{first} · {z0}")))
                                .when(variable, |panel| panel.child(label("port-result-z0-variable",
                                    "주파수에 따라 달라지는 Z0입니다. 아래에서 표본을 선택하십시오.".to_owned())))
                                .child(label("port-result-z0-name", format!("결과 · {}", text(&result["label"]))))
                                .child(label("port-result-z0-revision",
                                    format!("{revision_title} {}", text(&result["source_revision"]["id"]))))
                                .child(label("port-result-input-revision",
                                    format!("해석 당시 입력 개정 {}", text(&conditions["input_revision"]))))
                                .child(label("port-result-input-snapshot",
                                    format!("계산 스냅샷 {}", text(&conditions["input_snapshot"]))))
                                .child(label("port-result-run", format!("계산 실행 {}", text(&conditions["run_id"]))))
                                .child(label("port-result-source-digest",
                                    format!("결과 SHA-256 {}", text(&result["pin"]["dataset_sha256"]))));
                        }
                        Err(error) =>
                        {
                            origin = "원문 확인 필요";
                            output = output.child(label("port-result-z0-error", error.to_string()));
                        }
                    }
                }
            }
        }
        let plane_id = match matched
        {
            true => "port-result-reference-plane",
            false => "port-result-reference-unknown",
        };
        let actual = text(&plane);
        let table = div().id("port-reference-table").accessibility_id("port-reference-table").role(Role::Table)
            .aria_label("급전과 결과의 기준 정보").aria_row_count(7).aria_column_count(4)
            .border_1().border_color(rgb(0xd5deea)).w_full().min_w_0().text_xs().flex().flex_col()
            .child(div().id("port-reference-header").accessibility_id("port-reference-header").role(Role::Row).aria_row_index(0)
                .px_1().py(px(2.)).flex().flex_wrap().gap_1().bg(rgb(0xeaf0f8))
                .children(TITLES.into_iter().enumerate().map(|(index, title)|
                {
                    div().id(format!("port-reference-heading-{index}")).role(Role::ColumnHeader)
                        .aria_label(title).aria_column_index(index).flex_basis(px(0.)).flex_grow(WEIGHTS[index]).min_w(px(145.)).child(title)
                })))
            .child(row(1, "port-source-physical-resistance", format!("물리 포트 저항 · {caption}"),
                ["물리 포트 저항".into(), resistance, source.into(), state.into()]))
            .child(row(2, "port-reference-normalization", format!("결과 정규화 Z0 · {normalization} · {point} · 급전 저항과 별도"),
                ["결과 정규화 Z0\n급전 저항과 별도".into(), normalization, origin.into(), point]))
            .child(row(3, "port-design-reference-plane", format!("급전 기준면 · {design}"),
                ["해석 기준면".into(), design.into(), "저장 급전".into(), "급전 정의".into()]))
            .child(row(4, plane_id, format!("결과 기준면 · {actual}"),
                ["결과 기준면".into(), actual.into(), origin.into(), plane_state(&port["reference_plane"], &plane).into()]))
            .child(row(5, "port-connector-state", "실장 커넥터 · 미정".into(),
                ["실물 커넥터와 실장".into(), "미정".into(), "해당 근거 없음".into(), "확인 전".into()]))
            .child(row(6, "port-measurement-reference-plane", "측정 기준면과 교정 · 미정".into(),
                ["측정 기준면과 교정".into(), "미정".into(), "해당 근거 없음".into(), "확인 전".into()]));
        (table, output)
    }
}
