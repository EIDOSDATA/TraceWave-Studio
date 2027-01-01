//! @brief 제조업체 자료의 편집값과 후보를 잃는 이동만 확인한다.

use super::{CatalogView, ReviewEditor};
use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*};
use serde_json::Value;
use uuid::Uuid;

/// @brief 검색 조건과 원문 ID를 요청한 시점 그대로 보관한다.
pub(super) enum Destination
{
    Search(usize, Value),
    Original(String, usize),
    Record(String, usize),
    Draft,
    Material,
    Apply,
    ResetPort,
    Return,
    Close,
}

/// @brief 확인하지 않은 이동은 현재 편집기의 내용과 후보 개정을 건드리지 않는다.
pub(super) struct Decision
{
    id: Uuid,
    destination: Destination,
    stay: FocusHandle,
}

impl Destination
{
    /// @brief 같은 자료의 원문 조각과 같은 재료의 재편집은 현재 후보를 유지한다.
    fn discards(&self, current: Option<&str>, editing: bool, reviewed: bool, material: bool) -> bool
    {
        match self
        {
            Self::Original(id, _) | Self::Record(id, _) if current == Some(id.as_str()) => false,
            Self::Material if material => editing,
            Self::Return | Self::ResetPort => editing,
            Self::Apply => false,
            _ => editing || reviewed,
        }
    }

    fn action(&self) -> &'static str
    {
        match self
        {
            Self::Search(..) => "검색 결과로 이동",
            Self::Original(..) | Self::Record(..) => "다른 원문 열기",
            Self::Draft => "원문 적층 초안으로 돌아가기",
            Self::Material => "재료 검토 열기",
            Self::Apply => "검토한 재료만 채택",
            Self::ResetPort => "기존 급전 좌표로 복원",
            Self::Return => "편집 전으로 돌아가기",
            Self::Close => "제조업체 자료 창 닫기",
        }
    }
}

impl CatalogView
{
    /// @brief 자료 창을 먼저 열어 두었을 때 검색과 원문을 유지한 채 첫 프로젝트에 연결한다.
    pub(crate) fn attach_project(&mut self, project: Entity<crate::workspace::Workspace>, cx: &mut Context<Self>)
    {
        if self.workspace.is_none()
        {
            self.workspace = Some(project);
            cx.notify();
        }
    }

    fn editor_inputs(&self) -> Vec<&Entity<Note>>
    {
        match &self.editor
        {
            Some(ReviewEditor::Layer(layer)) => vec![&layer.thickness, &layer.reason],
            Some(ReviewEditor::Port(port)) => port.inputs(),
            Some(ReviewEditor::Material(material)) => material.inputs(),
            None => Vec::new(),
        }
    }

    /// @brief 조합 중인 입력을 확정값이나 폐기 의사로 간주하지 않는다.
    pub(super) fn committed(&self, window: &mut Window, cx: &mut App) -> bool
    {
        let mut inputs = self.editor_inputs();
        inputs.extend([&self.query, &self.publisher, &self.layers, &self.connection.path]);
        if let Some(input) = inputs.iter().find(|input| input.read(cx).committed_value().is_none())
        {
            input.read(cx).focus.clone().focus(window, cx);
            return false;
        }
        true
    }

    fn protect(&mut self, target: Destination, window: &mut Window, cx: &mut Context<Self>) -> Option<Destination>
    {
        if let Some(decision) = &self.decision
        {
            decision.stay.focus(window, cx);
            return None;
        }
        if !self.committed(window, cx)
        {
            return None;
        }
        let current = self.source_data().and_then(|detail| detail["item"]["id"].as_str());
        let material = self.review.as_ref().is_some_and(|review| review.input["specification"]["source"].is_null());
        let hidden = matches!(target, Destination::Apply) && self.review.as_ref()
            .is_some_and(|review| review.deferred.iter().any(Option::is_some));
        if !hidden && !target.discards(current, self.editor.is_some(), self.review.is_some(), material)
        {
            return Some(target);
        }
        let stay = cx.focus_handle().tab_index(0).tab_stop(true);
        stay.focus(window, cx);
        self.decision = Some(Decision { id: Uuid::new_v4(), destination: target, stay });
        cx.notify();
        None
    }

    /// @brief 시스템 닫기와 본창 종료에서도 같은 확인을 거친다.
    pub(crate) fn can_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        if self.protect(Destination::Close, window, cx).is_none()
        {
            window.activate_window();
            return false;
        }
        true
    }

    pub(super) fn request(&mut self, target: Destination, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(target) = self.protect(target, window, cx)
        {
            self.proceed(target, window, cx);
        }
    }

    /// @brief 새 조회가 실패하면 현재 후보와 입력이 남아 있으므로 편집기로 복귀한다.
    fn proceed(&mut self, target: Destination, window: &mut Window, cx: &mut Context<Self>)
    {
        match target
        {
            Destination::Search(kind, input) => self.show_page(kind, input, cx),
            Destination::Original(id, offset) => self.show_original(&id, offset, cx),
            Destination::Record(id, index) =>
            {
                if self.open_record(&id, index, window, cx)
                {
                    return;
                }
            }
            Destination::Draft => self.show_draft(cx),
            Destination::Material => self.edit_material(window, cx),
            Destination::Apply => self.apply_project(cx),
            Destination::ResetPort =>
            {
                self.review_port(true, window, cx);
                return;
            }
            Destination::Return =>
            {
                let port = matches!(self.editor, Some(ReviewEditor::Port(_)));
                // @brief 편집 전에 보였던 이전 채택 요청은 버리되 후보와 코어의 명령 ID는 그대로 둔다.
                if let Some(review) = &mut self.review && review.comparison.is_some()
                {
                    review.id.advance();
                }
                self.close_editor(window, cx);
                if !port
                {
                    self.resume_editing(window, cx);
                }
                return;
            }
            Destination::Close =>
            {
                window.remove_window();
                return;
            }
        }
        self.resume_editing(window, cx);
    }

    fn resume_editing(&self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let (Some(ReviewEditor::Port(editor)), Some(review)) = (&self.editor, &self.review)
        {
            editor.focus_input(&review.ports[editor.index], window, cx);
        }
        else if let Some(ReviewEditor::Layer(editor)) = &self.editor
            && let Some((input, _)) = &editor.rejection
        {
            input.read(cx).focus.clone().focus(window, cx);
        }
        else
        {
            let input = self.editor_inputs().into_iter().next().unwrap_or(&self.query);
            input.read(cx).focus.clone().focus(window, cx);
        }
        if self.editor.is_some()
        {
            self.scroll.set_offset(Default::default());
        }
        cx.notify();
    }

    /// @brief 같은 복원을 다시 요청한 경우에도 현재 확인창에서 받은 결정만 실행한다.
    fn decide(&mut self, id: Uuid, discard: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(pending) = self.decision.take_if(|decision| decision.id == id) else
        {
            return;
        };
        if discard
        {
            self.proceed(pending.destination, window, cx);
        }
        else
        {
            self.resume_editing(window, cx);
        }
    }

    /// @brief 뒤의 명령을 탭 순서에서 제외하고 계속 편집을 기본 선택으로 둔다.
    pub(super) fn decision_panel(&self, pending: &Decision, cx: &mut Context<Self>) -> Div
    {
        let id = pending.id;
        let (warning, confirm) = match pending.destination
        {
            Destination::Apply => (
                "미정 또는 관측값으로 바꾼 물성의 직접 입력과 근거를 버리고 검토한 재료만 채택합니다.",
                "제외한 값 버리고 채택",
            ),
            Destination::ResetPort => (
                "이 급전의 후보 좌표와 편집 중인 값을 버리고 원래 좌표로 복원합니다. 다른 층의 변경은 유지됩니다.",
                "기존 좌표로 복원",
            ),
            Destination::Return => (
                "현재 편집기의 입력만 버립니다. 이미 검토한 후보와 프로젝트는 유지됩니다.",
                "입력 버리고 돌아가기",
            ),
            _ => (
                "이동하면 아직 채택하지 않은 편집값과 후보가 사라집니다. 프로젝트 개정은 바뀌지 않습니다.",
                "입력 버리고 진행",
            ),
        };
        crate::panel()
            .child(section_title("미적용 기판 입력"))
            .child(div().id("catalog-decision").accessibility_id("catalog-decision").role(Role::Alert)
                .aria_label(format!("{} · {warning}", pending.destination.action()))
                .child(label("catalog-destination", pending.destination.action().to_owned()))
                .child(warning))
            .child(div().id(format!("catalog-decision-actions-{id}")).flex().gap_2()
                .child(control("catalog-stay", "계속 편집", 0).track_focus(&pending.stay)
                    .on_click(cx.listener(move |view, _, window, cx| view.decide(id, false, window, cx))))
                .child(control("catalog-discard", confirm, 1)
                    .on_click(cx.listener(move |view, _, window, cx| view.decide(id, true, window, cx)))))
            .on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    view.decide(id, false, window, cx);
                }
            }))
    }
}

#[cfg(test)]
mod tests
{
    use super::Destination;
    use serde_json::json;

    /// @brief 같은 원문의 조각은 계속 읽고 다른 원문과 새 검색은 먼저 확인한다.
    #[test]
    fn reading_the_same_record_keeps_pending_values()
    {
        let record = Destination::Record("source".into(), 4);
        assert!(!record.discards(Some("source"), true, true, false));
        assert!(record.discards(Some("other"), true, false, false));
        assert!(record.discards(Some("other"), false, true, false));
        let fragment = Destination::Original("source".into(), 1024);
        assert!(!fragment.discards(Some("source"), true, true, false));
        assert!(fragment.discards(Some("other"), false, true, false));
        for target in [Destination::Search(4, json!({})), Destination::Draft, Destination::Close]
        {
            assert!(target.discards(None, true, false, false));
            assert!(target.discards(None, false, true, false));
            assert!(!target.discards(None, false, false, false));
        }
    }

    /// @brief 물성 후보 재편집과 적층 후보에서 물성 후보로 갈아타는 경우를 구별한다.
    #[test]
    fn a_material_review_only_reuses_its_own_input()
    {
        assert!(!Destination::Material.discards(None, false, true, true));
        assert!(Destination::Material.discards(None, false, true, false));
        assert!(Destination::Return.discards(None, true, true, false));
        assert!(Destination::ResetPort.discards(None, true, true, false));
        assert!(!Destination::Apply.discards(None, false, true, false));
    }
}
