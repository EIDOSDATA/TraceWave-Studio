//! @brief 진단과 단자 카드에서 연 실제 도체 위치를 구분해 원래 단추로 복귀한다.

use super::{PortView, Section, Workspace, rows, uuid};
use gpui::{Context, Window};
use uuid::Uuid;

/// @brief 위치를 조회한 순간의 저장 개정, 급전, 도체와 진입한 진단 행을 함께 기억한다.
pub(super) struct Location
{
    revision: Uuid,
    port: Uuid,
    terminal: Uuid,
    side: usize,
    diagnostic: Option<usize>,
}

impl Location
{
    /// @brief 선택이나 개정이 바뀌었을 때 사라진 단추에 초점을 보내지 않는다.
    fn current(&self, view: &PortView) -> bool
    {
        if view.section != Section::Terminals || view.editing() || view.review_open
            || view.selected != Some(self.port) || uuid(&view.report["revision_id"]) != Some(self.revision)
        {
            return false;
        }
        let Some(port) = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == Some(self.port)) else
        {
            return false;
        };
        let item = &port["terminals"][self.side];
        self.side < view.locate_focus.len() && uuid(&item["id"]) == Some(self.terminal) && item["name"].is_string()
            && self.diagnostic.is_none_or(|index| view.preflight.matches_location(port, self.revision, index, self.side))
    }
}

impl Workspace
{
    /// @brief 저장한 같은 쪽 단자만 실제 도면에서 찾고 숨긴 층은 기존 표시 상태를 지킨다.
    pub(super) fn locate_port_terminal(&mut self, revision: Uuid, terminal: Uuid, side: usize,
        diagnostic: Option<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(ports) = &self.port_view else
        {
            return;
        };
        let Some(port) = ports.selected else
        {
            return;
        };
        let origin = Location { revision, port, terminal, side, diagnostic };
        if self.design_is_editing() || self.project.saved_revision() != revision || !origin.current(ports)
        {
            return;
        }
        let error = self.locate_checked_conductor(revision, terminal, window, cx);
        if let Some(ports) = &mut self.port_view
        {
            ports.location = error.is_none().then_some(origin);
            ports.error = error;
            if ports.error.is_some()
            {
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }

    /// @brief 도면에서 Esc를 누르면 위치 진입 단추로 돌아간다. 초안이나 도면 선택은 바꾸지 않는다.
    pub(in crate::workspace) fn return_from_port_location(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(origin) = self.port_view.as_mut().and_then(|ports| ports.location.take()) else
        {
            return false;
        };
        let Some(ports) = &self.port_view else
        {
            return false;
        };
        if self.design_is_editing() || self.selected != Some(origin.terminal)
            || self.project.head() != origin.revision || self.project.saved_revision() != origin.revision
            || !origin.current(ports)
        {
            return false;
        }
        self.compact_design.show_properties();
        let target = match origin.diagnostic
        {
            Some(_) => &ports.preflight.locate_focus,
            None => &ports.locate_focus[origin.side],
        };
        target.focus(window, cx);
        cx.notify();
        true
    }
}
