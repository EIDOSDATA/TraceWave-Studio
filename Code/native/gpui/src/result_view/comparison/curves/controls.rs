//! @brief 원본 선택, 보기 전환과 곡선 제거 뒤 같은 번호의 명령만 받는다.

use super::{ComparisonView, Library, LIMIT, channel_name, same_result};
use crate::workspace::{FocusTarget, Workspace, named_control};
use gpui::{Context, Div, FocusHandle, Stateful, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) enum Action
{
    Select,
    Visibility,
    Remove,
}

pub(in crate::result_view::comparison) struct Curves
{
    pub(super) library: Library,
    pub(super) folded: bool,
    pub(in crate::result_view::comparison) inspecting: bool,
    pub(super) notice: Option<String>,
    pub(super) generation: Uuid,
    add: FocusTarget,
    pub(super) open: FocusTarget,
    pub(super) back: FocusTarget,
    pub(super) alert: FocusTarget,
    pub(super) fold: FocusTarget,
    pub(super) charts: [FocusTarget; 3],
    pub(super) rows: Vec<[FocusTarget; 3]>,
}

impl Curves
{
    pub(in crate::result_view::comparison) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            library: Library::default(),
            folded: false,
            inspecting: false,
            notice: None,
            generation: Uuid::new_v4(),
            add: FocusTarget::new(44, window, cx),
            open: FocusTarget::new(46, window, cx),
            back: FocusTarget::new(42, window, cx),
            alert: FocusTarget::new(45, window, cx),
            fold: FocusTarget::new(46, window, cx),
            charts: std::array::from_fn(|index| FocusTarget::new(71 + index as isize, window, cx)),
            rows: (0..LIMIT).map(|slot| std::array::from_fn(|column|
                FocusTarget::new(47 + (3 * slot + column) as isize, window, cx))).collect(),
        }
    }

    /// @brief 같은 번호를 다시 사용해도 예전 곡선의 입력을 전달하지 않는다.
    pub(super) fn change(&mut self)
    {
        self.inspecting = true;
        self.reset_notice();
    }

    /// @brief 원본 후보를 바꾸면 옛 추가 안내를 지우되 고정 곡선과 표시 여부는 유지한다.
    pub(in crate::result_view::comparison) fn reset_notice(&mut self)
    {
        self.notice = None;
        self.generation = Uuid::new_v4();
    }

    pub(super) fn failure(&mut self, message: String) -> FocusHandle
    {
        self.notice = Some(message);
        self.alert.handle()
    }

    /// @brief 사용자가 표시를 끄면 자료와 번호는 보존한다. 제거는 비교 원본과 프로젝트를 바꾸지 않는다.
    fn act(&mut self, project: &Project, slot: usize, action: Action, pending: bool) -> Option<FocusHandle>
    {
        let curve = self.library.slots[slot].as_mut()?;
        self.library.selected = Some(slot);
        match action
        {
            Action::Select => Some(self.rows[slot][0].handle()),
            Action::Visibility =>
            {
                if curve.visible
                {
                    curve.visible = false;
                }
                else if let Err(error) = curve.reload(project)
                {
                    return Some(self.failure(format!("{}번 곡선의 원본을 확인한 뒤 다시 표시하세요. {error}", slot + 1)));
                }
                Some(self.rows[slot][1].handle())
            }
            Action::Remove =>
            {
                self.library.remove(slot);
                if let Some(next) = self.library.selected
                {
                    return Some(self.rows[next][0].handle());
                }
                if pending
                {
                    return Some(self.add.handle());
                }
                self.notice = Some("표시할 원본을 왼쪽 목록에서 선택하세요.".to_owned());
                Some(self.alert.handle())
            }
        }
    }
}

/// @brief 예비 원본이 같아도 곡선 추가·제거 후에는 이전 단추로 중복 등록 경고를 띄우지 않는다.
struct AddCurve
{
    generation: Uuid,
    pin: Value,
}

impl AddCurve
{
    fn new(generation: Uuid, pending: &Value) -> Self
    {
        Self { generation, pin: serde_json::json!({"source":pending["source"], "pin":pending["pin"]}) }
    }

    fn id(&self) -> String
    {
        format!("comparison-curve-add-{}", self.generation)
    }

    fn permits(&self, current: Uuid, detail: &Value) -> bool
    {
        self.generation == current && same_result(detail, &self.pin)
    }
}

impl ComparisonView
{
    /// @brief 원본 이름과 채널을 표시한 시점의 선택과 비교 세대를 함께 검사한다.
    pub(in crate::result_view::comparison) fn add_curve(&self, pending: &Value, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let request = AddCurve::new(self.curves.generation, pending);
        let wrapper = div().id(request.id());
        let channel = self.curve_channel(pending);
        let kind = pending["descriptor"]["parameter_kind"].as_str().unwrap_or_default();
        let title = format!("곡선 추가 · {}", channel_name(kind, channel));
        let button = named_control("comparison-curve-add", title, 44);
        let action = self.page_command(button, cx, move |view, project|
        {
            let curves = &mut view.comparison.curves;
            if !request.permits(curves.generation, &view.detail)
            {
                return None;
            }
            curves.change();
            curves.folded = false;
            match curves.library.add(project, &view.detail, channel)
            {
                Ok(slot) => Some(curves.rows[slot][0].handle()),
                Err(message) => Some(curves.failure(message)),
            }
        });
        wrapper.child(self.curves.add.track(action))
    }

    /// @brief 목록을 접어도 차트와 고정 비교 쌍은 남긴다.
    pub(super) fn fold_curves(&self, cx: &mut Context<Workspace>) -> Div
    {
        let title = if self.curves.folded
        {
            "곡선 목록 펼치기"
        }
        else
        {
            "곡선 목록 접기"
        };
        let generation = self.curves.generation;
        let button = named_control("comparison-curve-fold", title, 46).aria_expanded(!self.curves.folded);
        self.curves.fold.track_section(self.page_command(button, cx, move |view, _|
        {
            let curves = &mut view.comparison.curves;
            if curves.generation != generation
            {
                return None;
            }
            curves.change();
            curves.folded = !curves.folded;
            Some(curves.fold.handle())
        }))
    }

    pub(super) fn curve_action(&self, button: Stateful<Div>, slot: usize, action: Action, cx: &mut Context<Workspace>) -> Div
    {
        let generation = self.curves.generation;
        let button = self.page_command(button, cx, move |view, project|
        {
            let curves = &mut view.comparison.curves;
            if curves.generation != generation || curves.folded
            {
                return None;
            }
            curves.change();
            curves.act(project, slot, action, view.detail.is_object())
        });
        self.curves.rows[slot][action as usize].track(button)
    }
}

#[cfg(test)]
mod tests
{
    use super::{AddCurve, Uuid};
    use serde_json::json;

    /// @brief 같은 원본을 고정하거나 제거한 뒤 접근성 단추와 지연된 실행을 함께 만료한다.
    #[test]
    fn add_control_is_bound_to_the_original_curve_list()
    {
        let source = json!({"source":{"kind":"solver","id":1},"pin":{"identity_hash":"a","dataset_sha256":"b"}});
        let first = AddCurve::new(Uuid::new_v4(), &source);
        let after = AddCurve::new(Uuid::new_v4(), &source);
        assert_ne!(first.id(), after.id());
        assert!(first.permits(first.generation, &source));
        assert!(!first.permits(after.generation, &source));
        let mut other = source;
        other["source"]["id"] = json!(2);
        assert!(!first.permits(first.generation, &other));
    }
}
