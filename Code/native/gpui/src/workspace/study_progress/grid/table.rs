//! @brief 같은 기본 간격을 쓰는 전계 격자도 실제 점 수와 예상 메모리로 구분한다.

use super::{Value, digits, entries, identity};
use super::super::{StudyProgress, adaptive::level_text, state};
use crate::result_view::table_with_spans;
use gpui::{Div, Role, Stateful, div, prelude::*, px, rgb};

/// @brief 검증한 양수만 단위와 함께 표시한다. 확인할 수 없는 값을 0으로 채우지 않는다.
pub(super) fn resources(row: Option<&Value>) -> [String; 2]
{
    if let Some(row) = row
        && let (Some(points), Some(bytes)) = (row["grid_points"].as_u64(), row["estimated_memory_bytes"].as_u64())
        && points > 0 && bytes > 0
    {
        return [digits(points), format!("{} MiB", digits(bytes.div_ceil(1024 * 1024)))];
    }
    ["확인 불가".to_owned(), "확인 불가".to_owned()]
}

/// @brief 기준 재사용과 새로 봉인한 결과는 준비·해석 상태에서 분리한다.
fn cells(index: usize, case: &Value, adaptive: &Value, checked: Option<&Value>) -> Vec<String>
{
    let result = if index == 0 && adaptive["baseline_reused"] == true
    {
        "재사용"
    }
    else if identity(&case["result_id"]).is_some()
    {
        "봉인됨"
    }
    else
    {
        "대기"
    };
    let grid = case["grid_mm"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value} mm"));
    let mut row = vec![level_text(adaptive.is_object(), index), grid];
    if adaptive.is_object()
    {
        row.extend(resources(checked));
    }
    row.extend([state(&case["prepare"]).to_owned(), state(&case["solve"]).to_owned(), result.to_owned()]);
    row
}

impl StudyProgress
{
    /// @brief 기존 고정 격자 표의 열과 순서를 유지하고 전계 연구에서만 자원 열을 표시한다.
    pub(in crate::workspace::study_progress) fn grid_table(&self, report: &Value) -> Stateful<Div>
    {
        let adaptive = &report["field_adaptive"];
        let checked = self.grid.rows(report);
        let states = entries(&report["cases"]).iter().enumerate().map(|(index, case)|
        {
            let row = cells(index, case, adaptive, checked.and_then(|rows| rows.get(index)));
            (format!("study-progress-case-{index}"), row)
        }).collect();
        let (titles, spans): (&[&str], &[u16]) = if adaptive.is_object()
        {
            (&["수준", "기본 격자", "격자점 수", "예상 메모리", "준비", "해석", "결과"], &[4, 3, 3, 4, 3, 3, 3])
        }
        else
        {
            (&["수준", "격자", "준비", "해석", "결과"], &[1, 2, 2, 2, 2])
        };
        div().id("study-progress-table-focus").accessibility_id("study-progress-table-focus").role(Role::Group)
            .aria_label("격자 수준과 실제 작업 단계").track_focus(&self.progress).anchor_scroll(Some(self.table_anchor.clone()))
            .border_1().border_color(rgb(0xd5deea)).rounded(px(3.))
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xeff6ff)))
            .child(table_with_spans("study-progress-table", "연구 후보 진행", titles, spans, states))
    }
}
