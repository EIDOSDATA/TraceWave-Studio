//! @brief 이벤트에 표시한 참조 격자와 계산 단계를 작업 상태 및 원본 식별자와 구분해 검색한다.

use super::{Value, row_label, state, text};

/// @brief 확정한 소문자 검색어를 모두 만족하는 행만 남긴다. 단위가 붙은 수치는 격자 원값과 대조한다.
pub(super) fn matches_query(row: &Value, query: &str) -> bool
{
    let source = &row["reference"];
    let campaign = source["campaign"].as_str().unwrap_or_default();
    let haystack = format!("{} {} {} {} {} {} {} {campaign}", row_label(row), text(&row["job_id"]),
        text(&row["run_id"]), text(&row["revision"]), text(&row["state"]), state(&row["state"]),
        text(&row["phase"])).to_lowercase();
    let mut terms = query.split_whitespace().peekable();
    while let Some(term) = terms.next()
    {
        if !source.is_null()
        {
            let number = term.strip_suffix("mm");
            if let Ok(grid) = number.unwrap_or(term).parse::<f64>()
                && (number.is_some() || terms.next_if_eq(&"mm").is_some())
            {
                if !grid.is_finite() || grid <= 0.0 || source["grid_mm"].as_f64() != Some(grid)
                {
                    return false;
                }
                continue;
            }
            if matches!(term, "계획" | "준비" | "해석" | "재후처리")
                && term != crate::core_display::reference_phase(text(&source["phase"]))
            {
                return false;
            }
        }
        if !haystack.contains(term)
        {
            return false;
        }
    }
    true
}
