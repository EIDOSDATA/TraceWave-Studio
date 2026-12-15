//! @brief 연구 격자와 해석 조건을 두 열로 배치하고 좁은 화면에서는 열을 이어서 표시한다.

use super::{GridStudy, Workspace, control, feedback::{Issue, Target}, field_pair, label, navigation::command, rows, section_title};
use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};

impl GridStudy
{
    /// @brief 같은 입력 엔티티를 유지하며 왼쪽에 수준 순서, 오른쪽에 공통 조건을 표시한다.
    pub(super) fn setup(&self, issue: Option<&Issue>, cx: &mut Context<Workspace>) -> Div
    {
        let mut levels = div().flex().flex_wrap().gap_2();
        if self.levels.len() < super::levels::PATHS.len()
        {
            levels = levels.child(command(control("grid-study-level-add", "수준 추가", 48),
                cx, Workspace::add_study_level));
        }
        if self.levels.len() > 1
        {
            levels = levels.child(command(control("grid-study-level-remove", "마지막 수준 삭제", 49),
                cx, Workspace::remove_study_level));
        }
        let grid = column("격자 수준 · 거친 격자부터", 244.)
            .child(self.fields[0].render())
            .children(self.levels.iter().enumerate().map(|(index, field)|
            {
                let warning = issue.filter(|problem| problem.target == Target::Level(index));
                field.render().when_some(warning, |row, problem| row.child(problem.alert()))
            }))
            .child(levels)
            .child(label("grid-study-manual-levels",
                "지정한 격자 수준을 차례로 계산합니다. 전계에 따라 수준을 자동 추가하지 않습니다.".to_owned()))
            .child(label("grid-study-adaptive-path",
                "단일 급전 전계의 적응 연구는 별도입니다. 결과의 수렴 연구에서 당시 영역과 반복 예산을 확인할 수 있습니다.".to_owned())
                .p_2().bg(rgb(0xf4f7fb)));
        let mut settings = column("공통 해석 조건", 320.);
        if self.direct_frequency()
        {
            let count = rows(&self.template["settings"]["frequency_hz"]["points"]).len();
            settings = settings.child(label("grid-study-direct", format!("저장한 직접 주파수 표본 {count}점")));
        }
        else
        {
            settings = settings.child(field_pair(&self.fields[1], &self.fields[2]))
                .child(self.fields[3].render());
        }
        let policy = if self.graded_air
        {
            "균일 공기 격자로 전환"
        }
        else
        {
            "성장 공기 격자 사용"
        };
        let toggle = command(control("grid-study-air-policy", policy, 59), cx, Workspace::toggle_study_air);
        settings = settings.child(field_pair(&self.fields[4], &self.fields[7]))
            .child(field_pair(&self.fields[5], &self.fields[6]))
            .child(div().flex().child(toggle))
            .when(self.graded_air, |column|
            {
                column.child(field_pair(&self.fields[8], &self.fields[9]))
            });
        div().flex().flex_wrap().items_start().gap_3().child(grid).child(settings)
    }
}

/// @brief 숫자 입력의 폭을 확보하고 기존 입력란 이름과 탭 순서를 유지한다.
fn column(title: &'static str, minimum: f32) -> Div
{
    div().flex_1().min_w(px(minimum)).flex().flex_col().gap_2()
        .child(section_title(title).text_sm().font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)).px_2().py_2())
}
