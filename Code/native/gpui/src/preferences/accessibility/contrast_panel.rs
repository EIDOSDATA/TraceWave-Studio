//! @brief 글자와 선택 표시의 대비를 같은 계산값으로 판정하고 화면과 보조 기술에 전달한다.

use super::{SystemColors, contrast::ratio};
use gpui::{Div, Role, Stateful, div, prelude::*, px, rgb};

const MINIMUM: f64 = 4.5;
const NAMES: [&str; 4] = ["완료", "주의", "미정", "선택"];

/// @brief 표시 자릿수로 반올림하기 전에 각 색상 쌍의 충족 여부를 확정한다.
pub(super) struct ContrastReport
{
    values: [f64; 4],
}

impl ContrastReport
{
    /// @brief 상태 세 쌍과 선택한 글자 한 쌍의 순서를 고정한다.
    pub(super) fn new(samples: [(u32, u32); 3], selection: (u32, u32)) -> Self
    {
        let [ok, warning, unknown] = samples.map(|(text, fill)| ratio(text, fill));
        Self { values: [ok, warning, unknown, ratio(selection.0, selection.1)] }
    }

    /// @brief 4.50으로 반올림되는 미달 값은 경계 아래임을 표시한다.
    fn number(&self, index: usize) -> String
    {
        let value = self.values[index];
        let display = format!("{value:.2}");
        if value < MINIMUM && display == format!("{MINIMUM:.2}")
        {
            return format!("<{display}");
        }
        display
    }

    /// @brief 미달한 상태 이름을 빠짐없이 읽고 한 항목의 실패도 전체 통과로 안내하지 않는다.
    fn verdict(&self) -> String
    {
        let below = NAMES.into_iter().zip(self.values).filter_map(|(name, value)|
        {
            (value < MINIMUM).then_some(name)
        }).collect::<Vec<_>>();
        if below.is_empty()
        {
            format!("{MINIMUM}대 1 이상")
        }
        else
        {
            format!("{} 미달 · 기준 {MINIMUM}대 1", below.join("·"))
        }
    }

    /// @brief 색과 무관하게 항목별 수치와 기준 미달 여부를 접근성 이름에 남긴다.
    pub(super) fn description(&self) -> String
    {
        let rows = NAMES.iter().enumerate().map(|(index, name)|
        {
            format!("{name} {}", self.number(index))
        }).collect::<Vec<_>>();
        format!("글자 대비 · {} (대 1) · {}", rows.join(" · "), self.verdict())
    }

    /// @brief 두 열에 이름과 수치를 정렬하고 사용자 시스템의 전경과 배경을 그대로 사용한다.
    pub(super) fn draw(&self, colors: Option<SystemColors>) -> Stateful<Div>
    {
        let edge = colors.map_or(0xd5deea, |system| system.foreground);
        let name = self.description();
        let mut grid = div().w_full().grid().grid_cols(2).gap_x_3();
        for (index, label) in NAMES.iter().enumerate()
        {
            grid = grid.child(div().min_w_0().flex().justify_between().gap_1()
                .child(*label).child(self.number(index)));
        }
        div().id("preferences-preview-ratios").accessibility_id("preferences-preview-ratios")
            .role(Role::Label).aria_label(name.clone()).aria_value(name)
            .flex().flex_col().border_y_1().border_color(rgb(edge)).px_1().py(px(2.))
            .child(div().flex().flex_wrap().justify_between().gap_1()
                .font_weight(gpui::FontWeight::SEMIBOLD).child("글자 대비").child(self.verdict()))
            .child(grid)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 화면에 4.50으로 보이는 미달 수치를 경계값과 구분한다.
    #[test]
    fn checks_unrounded_values_at_the_threshold()
    {
        let report = ContrastReport { values: [4.4999, 4.5, 4.5001, 4.49] };
        assert_eq!(report.number(0), "<4.50");
        assert_eq!(report.number(1), "4.50");
        assert_eq!(report.verdict(), "완료·선택 미달 · 기준 4.5대 1");
        assert!(report.description().contains("미정 4.50 · 선택 4.49"));
    }

    /// @brief 기준과 같은 값은 충족하며 낮은 값이 여럿이면 이름을 모두 보여 준다.
    #[test]
    fn reports_all_low_pairs_and_accepts_exact_limit()
    {
        let boundary = ContrastReport { values: [MINIMUM; 4] };
        assert_eq!(boundary.verdict(), "4.5대 1 이상");
        let invisible = ContrastReport::new([(0, 0); 3], (0xffffff, 0xffffff));
        assert_eq!(invisible.verdict(), "완료·주의·미정·선택 미달 · 기준 4.5대 1");
    }
}
