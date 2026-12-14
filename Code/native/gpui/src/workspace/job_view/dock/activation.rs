//! @brief 이전 도크의 행과 펼치기 명령이 다른 탭이나 바뀐 작업으로 이어지지 않도록 한다.

use super::{JobDock, Pane, Workspace, identity, text};
use crate::workspace::TargetDeparture;
use gpui::{AccessibleAction, Context, Div, Stateful, prelude::*};
use serde_json::Value;
use std::rc::Rc;
use uuid::Uuid;

/// @brief 열릴 때의 화면, 도크 선택과 작업 요약을 한 명령에 묶는다.
pub(super) struct Origin
{
    pane: Pane,
    dock: JobDock,
    generation: Uuid,
    selected: Option<(usize, Value)>,
}

impl Origin
{
    /// @brief 펼치기는 화면에 그린 탭만 열 수 있다.
    pub(super) fn expand(workspace: &Workspace) -> Self
    {
        Self
        {
            pane: workspace.pane,
            dock: workspace.job_dock,
            generation: workspace.job_dock_generation,
            selected: None,
        }
    }

    /// @brief 작업 요약은 표시한 행과 원본 개정, 실행 ID 및 상태까지 대조한다.
    pub(super) fn row(workspace: &Workspace, row: &Value, index: usize) -> Self
    {
        Self {selected: Some((index, row.clone())), ..Self::expand(workspace)}
    }

    /// @brief 자동화 이름은 유지하되 다시 선택한 탭에 예전 접근성 노드를 연결하지 않는다.
    pub(super) fn key(&self, id: &str) -> String
    {
        let mut key = format!("{id}-{}-{}", self.pane.title(), self.generation);
        if let Some((index, row)) = &self.selected
        {
            key.push_str(&format!("-{index}-{}-{}-{}", text(&row["id"]), text(&row["run_id"]), text(&row["state"])));
        }
        key
    }

    /// @brief 렌더 시점 이후 새로 접수한 작업이 요약의 같은 자리에 들어와도 원래 선택을 바꾸지 않는다.
    fn matches(&self, pane: Pane, dock: JobDock, generation: Uuid, current: &[Value]) -> bool
    {
        self.pane == pane && self.dock == dock && self.generation == generation
            && self.selected.as_ref().is_none_or(|(index, row)| current.get(*index) == Some(row))
    }

    /// @brief 포인터와 키보드, 접근성 호출 모두 미적용 입력 확인을 거친 뒤 상세 화면으로만 이동한다.
    pub(super) fn bind(self, button: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            if workspace.target_departure.is_some()
            {
                return;
            }
            let current = self.selected.as_ref().map(|(index, _)| workspace.project.desktop_job_preview(index + 1))
                .unwrap_or_default();
            if !self.matches(workspace.pane, workspace.job_dock, workspace.job_dock_generation, &current)
            {
                return;
            }
            if let Some((_, row)) = &self.selected
            {
                if let Some(id) = identity(&row["id"])
                    && !workspace.request_target_departure(TargetDeparture::SelectDockJob(id), window, cx)
                {
                    workspace.expand_dock_job(id, window, cx);
                }
            }
            else if !workspace.request_target_departure(TargetDeparture::ExpandDock(self.dock), window, cx)
            {
                workspace.expand_job_dock(self.dock, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 같은 탭으로 돌아오거나 요약의 작업, 상태 및 표시 순서가 달라지면 기존 명령은 만료된다.
    #[test]
    fn rejects_old_dock_and_replaced_preview()
    {
        let row = json!({"id":"a","run_id":"r","state":"queued","revision":"input"});
        let generation = Uuid::new_v4();
        let mut origin = Origin {pane: Pane::Results, dock: JobDock::Jobs, generation, selected: None};
        assert!(origin.matches(Pane::Results, JobDock::Jobs, generation, &[]));
        assert!(!origin.matches(Pane::Results, JobDock::Events, generation, &[]));
        assert!(!origin.matches(Pane::Design, JobDock::Jobs, generation, &[]));
        let key = origin.key("expand");
        origin.generation = Uuid::new_v4();
        assert_ne!(origin.key("expand"), key);
        assert!(!origin.matches(Pane::Results, JobDock::Jobs, generation, &[]));
        origin.selected = Some((0, row.clone()));
        let accepts = |rows: &[Value]| origin.matches(Pane::Results, JobDock::Jobs, origin.generation, rows);
        assert!(accepts(std::slice::from_ref(&row)));
        assert!(!accepts(&[]));
        assert!(!accepts(&[Value::Null, row.clone()]));
        for field in ["id", "run_id", "state", "revision"]
        {
            let mut changed = row.clone();
            changed[field] = json!("changed");
            assert!(!accepts(&[changed]));
        }
    }
}
