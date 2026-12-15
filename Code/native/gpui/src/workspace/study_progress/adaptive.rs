//! @brief 반복 상한과 완료 판정을 구분하고 전계 연구와 같은 보고서를 오간다.

use super::{DesktopStudyAction, Pane, StudyProgress, Uuid, Value, Workspace, completed_cases, control, identity, state};
use gpui::{AccessibleAction, Context, Div, Stateful, Window, prelude::*};
use std::rc::Rc;

/// @brief 접근성 범위와 진행 막대, 상태 문장을 같은 집계로 만든다.
pub(super) struct ProgressRange
{
    pub(super) completed: usize,
    pub(super) total: usize,
    pub(super) summary: String,
}

impl ProgressRange
{
    /// @brief 고정 격자는 전체 후보, 적응 연구는 실제 반복 상한에 대해 완료한 회차를 표시한다.
    pub(super) fn read(report: &Value, cases: &[Value]) -> Self
    {
        let status = state(&report["state"]);
        let adaptive = &report["field_adaptive"];
        if adaptive.is_object()
        {
            let completed = adaptive["completed_rounds"].as_u64().unwrap_or_default() as usize;
            let total = adaptive["max_rounds"].as_u64().unwrap_or_default() as usize;
            let summary = format!("{status} · 반복 {completed}회 완료 · 상한 {total}회");
            return Self { completed, total, summary };
        }
        let completed = completed_cases(cases);
        let total = cases.len();
        let summary = format!("{status} · 후보 {completed}개 완료 · 총 {total}개");
        Self { completed, total, summary }
    }
}

/// @brief 기준 격자와 세분화 회차를 작업 기록에 쓰는 수준 번호와 나란히 표시한다.
pub(super) fn level_text(adaptive: bool, index: usize) -> String
{
    if !adaptive
    {
        return (index + 1).to_string();
    }
    if index == 0
    {
        return "1 · 기준".to_owned();
    }
    format!("{} · 반복 {index}회", index + 1)
}

/// @brief 처음부터 있던 기준 결과와 이번 연구에서 직접 수행한 기준 작업을 구분한다.
pub(super) fn baseline(report: &Value) -> Option<String>
{
    let reuse = report["field_adaptive"]["baseline_reused"].as_bool()?;
    let source = if reuse
    {
        "기준 실행 재사용"
    }
    else if identity(&report["cases"][0]["result_id"]).is_some()
    {
        "기준 격자 해석 완료"
    }
    else
    {
        "기준 격자 해석 전 또는 진행 중"
    };
    Some(format!("{source} · 기준 격자는 반복 횟수에서 제외합니다. 종료 사유는 연구 보고서에서 확인하세요."))
}

impl Workspace
{
    /// @brief 마우스와 키보드, 접근성 실행을 같은 연구 명령으로 전달한다.
    pub(crate) fn study_button(
        button: Stateful<Div>, cx: &mut Context<Workspace>,
        callback: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div>
    {
        let action = Rc::new(cx.listener(move |workspace, _: &(), window, cx| callback(workspace, window, cx)));
        let click = action.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
    }

    /// @brief 보고서에서 선택한 연구의 진행 표로 이동하되 작업을 접수하지 않는다.
    pub(crate) fn open_field_progress(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Results || self.has_input_review()
            || !self.results.as_ref().is_some_and(|view| view.selected_field_report(id))
        {
            return;
        }
        self.open_study_progress(Some(id), window, cx);
        if let Some(progress) = &self.study_progress
        {
            progress.progress.focus(window, cx);
        }
    }

    /// @brief 이전에 그린 단추가 뒤늦게 현재 선택이나 실행 상태를 변경하지 않게 한다.
    pub(super) fn showing_study(&self, id: Uuid, generation: Uuid) -> bool
    {
        self.pane == Pane::StudyProgress && !self.has_input_review()
            && self.study_progress.as_ref().is_some_and(|progress|
            {
                progress.selected == Some(id) && progress.generation == generation
            })
    }
}

impl StudyProgress
{
    /// @brief 실행 전부터 종료 후까지 현재 연구의 원래 보고서를 다시 읽는다.
    pub(super) fn report_button(&self, id: Uuid, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let generation = self.generation;
        let button = control("study-progress-report", "이 연구의 보고서 보기", 88);
        Workspace::study_button(button, cx, move |workspace, window, cx|
        {
            if !workspace.showing_study(id, generation)
            {
                return;
            }
            workspace.show_result_list(window, cx);
            if let Some(handle) = workspace.update_results(|view, project| view.reload_field_report(id, project))
            {
                handle.focus(window, cx);
            }
            cx.notify();
        })
    }

    /// @brief 명령을 그린 뒤 선택이나 연구 상태가 바뀌었다면 새 명령을 자동 실행하지 않는다.
    pub(super) fn study_command(&self, id: Uuid, report: &Value, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        let expected = report["state"].clone();
        let (title, action) = match expected.as_str()
        {
            Some("ready") => ("연구 시작", DesktopStudyAction::Start),
            Some("running" | "resuming") => ("연구 취소", DesktopStudyAction::Cancel),
            Some("cancelled" | "interrupted" | "failed" | "blocked") => ("연구 재개", DesktopStudyAction::Resume),
            _ => return None,
        };
        if !matches!(action, DesktopStudyAction::Cancel) && !self.grid.accepts(report)
        {
            return None;
        }
        let generation = self.generation;
        let button = control("study-progress-command", title, 72).track_focus(&self.action);
        Some(Workspace::study_button(button, cx, move |workspace, window, cx|
        {
            if !workspace.showing_study(id, generation)
                || !workspace.project.desktop_study_progress(id).is_ok_and(|current| current["state"] == expected)
            {
                return;
            }
            if let Some(progress) = &mut workspace.study_progress
            {
                progress.generation = Uuid::new_v4();
                if !matches!(action, DesktopStudyAction::Cancel) && !progress.grid.select(&workspace.project, id)
                {
                    progress.progress.focus(window, cx);
                    cx.notify();
                    return;
                }
            }
            workspace.control_study_progress(id, action, window, cx);
        }))
    }
}

#[cfg(test)]
mod tests
{
    use super::{ProgressRange, Uuid, baseline, level_text};
    use serde_json::json;

    /// @brief 재사용한 기준 결과 하나를 연구 전체 완료로 읽지 않고 조기 종료와 반복 상한을 구별한다.
    #[test]
    fn baseline_is_not_a_completed_round()
    {
        assert_eq!(level_text(true, 0), "1 · 기준");
        assert_eq!(level_text(true, 2), "3 · 반복 2회");
        let mut report = json!({
            "state":"ready", "cases":[{"result_id":Uuid::new_v4()}],
            "field_adaptive":{"max_rounds":2,"completed_rounds":0,"baseline_reused":true}
        });
        let range = ProgressRange::read(&report, report["cases"].as_array().unwrap());
        assert_eq!((range.completed, range.total), (0, 2));
        assert!(range.summary.contains("준비됨 · 반복 0회 완료"));
        assert!(baseline(&report).unwrap().contains("기준 실행 재사용"));
        report["field_adaptive"]["baseline_reused"] = json!(false);
        assert!(baseline(&report).unwrap().contains("기준 격자 해석 완료"));
        report["state"] = json!("completed");
        report["field_adaptive"]["completed_rounds"] = json!(1);
        report["cases"].as_array_mut().unwrap().push(json!({"result_id":Uuid::new_v4()}));
        let result = ProgressRange::read(&report, report["cases"].as_array().unwrap());
        assert_eq!((result.completed, result.total), (1, 2));
        assert!(result.summary.contains("반복 1회 완료 · 상한 2회"));
    }

    /// @brief 고정 격자 연구는 완료 후보의 개수와 전체 후보의 개수를 계속 사용한다.
    #[test]
    fn fixed_mesh_uses_all_cases()
    {
        assert_eq!(level_text(false, 2), "3");
        let report = json!({"state":"running", "cases":[{"result_id":Uuid::new_v4()}, {}, {}]});
        let range = ProgressRange::read(&report, report["cases"].as_array().unwrap());
        assert_eq!((range.completed, range.total), (1, 3));
        assert!(range.summary.contains("후보 1개 완료 · 총 3개"));
        assert!(baseline(&report).is_none());
    }
}
