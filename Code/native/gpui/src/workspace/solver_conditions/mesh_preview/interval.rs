//! @brief 현재 계산 구간과 축을 한 번에 선택하고 구간 단추부터 설정 경로까지 함께 드러낸다.

use super::{AXES, MeshPreview, Section, Workspace, rows};
use super::super::Pane;
use crate::workspace::focus_reveal;
use gpui::{Context, Div, FocusHandle, Pixels, ScrollHandle, Size, Window};
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

/// @brief 새 검사에서 같은 순번을 재사용하더라도 이전 선택의 초점과 노출 위치를 넘기지 않는다.
pub(in crate::workspace::solver_conditions) struct Selection
{
    pub(super) index: usize,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
    shown: Rc<Cell<Option<Size<Pixels>>>>,
}

impl Selection
{
    /// @brief 사용자가 직접 스크롤한 뒤에는 초점 또는 작업 영역 크기가 바뀌기 전까지 위치를 유지한다.
    pub(super) fn track(&self, panel: Div) -> Div
    {
        let focus = self.focus.clone();
        let scroll = self.scroll.clone();
        let shown = self.shown.clone();
        panel.on_children_prepainted(move |children, window, _|
        {
            if !focus.is_focused(window)
            {
                shown.set(None);
                return;
            }
            let size = scroll.bounds().size;
            if let (Some(first), Some(last)) = (children.first(), children.last())
                && shown.replace(Some(size)) != Some(size)
            {
                focus_reveal::reveal(&scroll, first.union(last), window);
            }
        })
    }
}

impl MeshPreview
{
    /// @brief 표시 순번과 계산 순번을 혼동해 최소 셀이나 축을 알 수 없는 구간을 열지 않는다.
    pub(in crate::workspace::solver_conditions) fn has_feed_gap(&self, index: usize) -> bool
    {
        let Self::Ready { report, .. } = self else
        {
            return false;
        };
        rows(&report["mesh"]["interval_report"]["intervals"]).get(index).is_some_and(|entry|
        {
            entry["kind"] == "feed_gap" && AXES.iter().any(|(key, _)| entry["axis"] == *key)
        })
    }
}

impl Workspace
{
    /// @brief 축, 구간, 국부 규칙과 물체 간극은 같은 저장 조건에서 계산한 현재 요청만 사용한다.
    pub(super) fn current_solver_mesh(&mut self, source: Uuid) -> Option<&mut MeshPreview>
    {
        if self.pane != Pane::Conditions || self.has_input_review()
        {
            return None;
        }
        let view = self.conditions.as_mut()?;
        if view.section != Section::Grid || view.error.is_some() || view.creation.is_open() || view.editing_conditions()
            || view.revision() != Some(self.project.saved_revision()) || self.project.head() != self.project.saved_revision()
        {
            return None;
        }
        let selected = view.selected?;
        view.preview.as_mut().filter(|preview| matches!(preview,
            MeshPreview::Ready { request, condition, .. } if *request == source && *condition == selected))
    }

    /// @brief 검사 결과에서 직접 이동하거나 같은 조건의 계산 구간을 누를 때 같은 선택 경로를 사용한다.
    pub(in crate::workspace::solver_conditions) fn select_solver_mesh_interval(&mut self, source: Uuid, index: usize,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let scroll = self.scroll.clone();
        let Some(MeshPreview::Ready { report, axis, interval, .. }) = self.current_solver_mesh(source) else
        {
            return;
        };
        let Some(entry) = rows(&report["mesh"]["interval_report"]["intervals"]).get(index) else
        {
            return;
        };
        let Some(target) = AXES.iter().position(|(key, _)| entry["axis"] == *key) else
        {
            return;
        };
        let focus = cx.focus_handle().tab_index(59 + index as isize).tab_stop(true);
        *axis = target;
        *interval = Some(Selection
        {
            index,
            focus: focus.clone(),
            scroll,
            shown: Rc::default(),
        });
        focus.focus(window, cx);
        cx.notify();
    }
}
