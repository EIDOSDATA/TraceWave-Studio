//! @brief 연구 격자와 해석 조건을 두 열로 배치하고 좁은 화면에서는 열을 이어서 표시한다.

use super::{GridStudy, Workspace, control, feedback::{Issue, Target}, field_pair, label, navigation::command, rows, section_title};
use super::{Pane, PlanStatus, StudyPage};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px, rgb};
use uuid::Uuid;

impl GridStudy
{
    /// @brief 같은 입력 엔티티를 유지하며 왼쪽에 수준 순서, 오른쪽에 공통 조건을 표시한다.
    pub(super) fn setup(&self, issue: Option<&Issue>, cx: &mut Context<Workspace>) -> Div
    {
        let request = self.level_controls;
        let mut levels = div().id(format!("grid-study-levels-{request}")).flex().flex_wrap().gap_2();
        for (edit, id, title, index) in [
            (LevelEdit::Add, "grid-study-level-add", "수준 추가", 48),
            (LevelEdit::Remove, "grid-study-level-remove", "마지막 수준 삭제", 49),
        ]
        {
            if edit.available(self.levels.len())
            {
                levels = levels.child(command(control(id, title, index), cx, move |view, window, cx|
                {
                    view.edit_study_levels(request, edit, window, cx);
                }));
            }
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
        let timeout = issue.filter(|problem| problem.target == Target::Timeout);
        let air_and_time = div().flex().items_start().gap_2()
            .child(div().flex_1().min_w_0().child(self.fields[4].render()))
            .child(div().flex_1().min_w_0().child(self.fields[7].render())
                .when_some(timeout, |row, problem| row.child(problem.alert())));
        settings = settings.child(air_and_time)
            .child(field_pair(&self.fields[5], &self.fields[6]))
            .child(div().flex().child(toggle))
            .when(self.graded_air, |column|
            {
                column.child(field_pair(&self.fields[8], &self.fields[9]))
            });
        div().flex().flex_wrap().items_start().gap_3().child(grid).child(settings)
    }
}

#[derive(Clone, Copy)]
enum LevelEdit
{
    Add,
    Remove,
}

impl LevelEdit
{
    /// @brief 표시에 사용한 개수 제한을 실제 실행 시점에도 검사한다.
    fn available(self, count: usize) -> bool
    {
        match self
        {
            Self::Add => count < super::levels::PATHS.len(),
            Self::Remove => count > 1,
        }
    }

    /// @brief 삭제한 수준을 다시 만들어 행 수가 같아져도 이전 요청은 유효하지 않다.
    fn accepts(self, request: Uuid, current: Uuid, count: usize) -> bool
    {
        request == current && self.available(count)
    }
}

impl Workspace
{
    /// @brief 현재 격자 목록에만 추가와 삭제를 허용하며 남은 수준의 원문은 유지한다.
    fn edit_study_levels(&mut self, request: Uuid, edit: LevelEdit, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::GridStudy
        {
            return;
        }
        let Some(study) = self.grid_study.as_mut().filter(|study|
        {
            study.page == StudyPage::Setup && study.decision.is_none() && !matches!(study.status, PlanStatus::Saved(_))
                && edit.accepts(request, study.level_controls, study.levels.len()) && !study.composing(cx)
        }) else
        {
            return;
        };
        match edit
        {
            LevelEdit::Add =>
            {
                let field = GridStudy::level(study.levels.len(), String::new(), &self.scroll, window, cx);
                study.levels.push(field);
            }
            LevelEdit::Remove =>
            {
                study.levels.pop();
            }
        }
        study.level_controls = Uuid::new_v4();
        if let Some(level) = study.levels.last()
        {
            level.focus(window, cx);
        }
        cx.notify();
    }
}

/// @brief 숫자 입력의 폭을 확보하고 기존 입력란 이름과 탭 순서를 유지한다.
fn column(title: &'static str, minimum: f32) -> Div
{
    div().flex_1().min_w(px(minimum)).flex().flex_col().gap_2()
        .child(section_title(title).text_sm().font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)).px_2().py_2())
}

#[cfg(test)]
mod tests
{
    use super::{LevelEdit, Uuid};

    /// @brief 후보 수가 복귀해도 제거한 행의 명령을 재사용할 수 없다.
    #[test]
    fn level_changes_require_the_rendered_list_and_current_limit()
    {
        let old = Uuid::new_v4();
        let current = Uuid::new_v4();
        for edit in [LevelEdit::Add, LevelEdit::Remove]
        {
            assert!(edit.accepts(current, current, 4));
            assert!(!edit.accepts(old, current, 4));
            assert!(!edit.accepts(old, current, 3));
        }
        assert!(!LevelEdit::Add.accepts(current, current, 6));
        assert!(!LevelEdit::Remove.accepts(current, current, 1));
    }
}
