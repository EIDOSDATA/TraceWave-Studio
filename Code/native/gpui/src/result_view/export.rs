//! @brief 고정 결과의 저장 경로 선택과 실제 교환 파일 게시 상태를 보여 준다.

use gpui::{AccessibleAction, Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

use crate::workspace::{FocusTarget, Workspace, control, scroll_focus_if};

pub(super) struct ExportView
{
    pending: Option<Uuid>,
    notice: Option<(String, bool)>,
    radiation_scope: Option<[usize; 2]>,
    radiation_focus: FocusTarget,
    focus: [FocusHandle; 5],
    anchor: ScrollAnchor,
    _scroll: [Subscription; 5],
}

#[derive(Clone, Copy)]
enum ExportKind
{
    Network(&'static str),
    FixedMarkers,
    Radiation { frequency: usize, theta: usize },
}

impl ExportView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let focus = std::array::from_fn(|index| cx.focus_handle().tab_index(78 + index as isize).tab_stop(true));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = std::array::from_fn(|index| {
            scroll_focus_if(&focus[index], &anchor, Window::last_input_was_keyboard, window, cx)
        });
        Self
        {
            pending: None,
            notice: None,
            radiation_scope: None,
            radiation_focus: FocusTarget::new(78, window, cx),
            focus,
            anchor,
            _scroll: subscriptions,
        }
    }

    /// @brief 원본을 바꾸면 이전 출력 요청과 표시를 지우고 키보드 위치는 유지한다.
    pub(super) fn reset(&mut self)
    {
        self.pending = None;
        self.notice = None;
        self.radiation_scope = None;
    }

    /// @brief 선택한 네트워크 원본에서 지원하는 형식만 표시한다.
    pub(super) fn render(&self, description: &Value, has_markers: bool, cx: &mut Context<Workspace>) -> Div
    {
        let formats = super::array(&description["available_exports"]);
        let buttons = [
            ("result-export-csv", "CSV 저장", "csv"),
            ("result-export-touchstone", "Touchstone 저장", "touchstone"),
            ("result-export-hdf5", "HDF5 저장", "hdf5"),
            ("result-export-source", "보존 원문 저장", "source"),
        ];
        let controls = buttons.into_iter().enumerate()
            .filter(|(_, (_, _, format))| formats.iter().any(|available| available == *format))
            .map(|(index, (id, label, format))| (index as isize, id, label, ExportKind::Network(format)))
            .chain(has_markers.then_some((buttons.len() as isize, "result-export-markers", "이 채널 고정 마커 CSV 저장", ExportKind::FixedMarkers)));
        let active = self.pending.is_none();
        div().flex().flex_col().gap_1()
            .child(div().id("result-export-formats").accessibility_id("result-export-formats").role(Role::Group)
                .aria_label("결과와 당시 조건 내보내기")
                .anchor_scroll(Some(self.anchor.clone())).flex().flex_wrap().gap_2()
                .children(controls.map(|(index, id, label, kind)| {
                    control(id, label, 78 + index).track_focus(&self.focus[index as usize])
                        .when(!active, |button| button.opacity(0.55).tab_stop(false))
                        .when(active, |button| button.on_click(cx.listener(move |workspace, _, _, cx| begin(workspace, kind, cx))))
                })))
            .when(self.radiation_scope.is_none(), |panel| panel.children(self.status()))
    }

    /// @brief 선택 표본 하나의 복사와 현재 θ 전체를 저장하는 외부 게시를 구별한다.
    pub(super) fn render_radiation(&self, frequency: usize, theta: usize, cx: &mut Context<Workspace>) -> Div
    {
        let active = self.pending.is_none();
        let kind = ExportKind::Radiation { frequency, theta };
        let activate = cx.listener(move |workspace, _: &(), _, cx| begin(workspace, kind, cx));
        let button = control("radiation-export", "현재 θ의 전체 φ 표 CSV 저장", 78)
            .when(!active, |button| button.opacity(0.55).tab_stop(false))
            .when(active, |button| button
                .on_click(cx.listener(move |workspace, _, _, cx| begin(workspace, kind, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx)));
        div().flex().flex_col().gap_1()
            .child(div().id("radiation-export-controls").child(self.radiation_focus.track(button)))
            .when(self.radiation_scope == Some([frequency, theta]), |panel| panel.children(self.status()))
    }

    /// @brief 현재 표와 다른 실행·주파수·극각에서 열린 저장 요청은 게시하지 않는다.
    fn matches_selection(kind: ExportKind, view: &super::ResultView) -> bool
    {
        match kind
        {
            ExportKind::Radiation { frequency, theta } =>
            {
                view.frequency == frequency && view.radiation.theta() == theta && view.radiation.current(view)
            }
            _ => true,
        }
    }

    /// @brief 다른 관측 결과의 저장 성공 안내를 현재 선택에 표시하지 않는다.
    fn status(&self) -> Option<gpui::Stateful<Div>>
    {
        self.notice.as_ref().map(|(message, failed)| {
            div().id("result-export-status").accessibility_id("result-export-status")
                .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone())
        })
    }
}

/// @brief 요청을 만든 원본과 선택을 경로 확인 직전에 다시 대조한 뒤 코어의 외부 게시 절차로 전달한다.
fn begin(workspace: &mut Workspace, kind: ExportKind, cx: &mut Context<Workspace>)
{
    let pending = workspace.update_results(|view, project| {
        if view.export.pending.is_some() || !view.detail.is_object() || !ExportView::matches_selection(kind, view)
        {
            return None;
        }
        view.export.radiation_scope = match kind
        {
            ExportKind::Radiation { frequency, theta } => Some([frequency, theta]),
            _ => None,
        };
        let prepared = match kind
        {
            ExportKind::Network(format) => project.prepare_result_export(&view.detail["source"], &view.detail["pin"], format),
            ExportKind::FixedMarkers => view.network.prepare_marker_export(project, &view.detail),
            ExportKind::Radiation { frequency, theta } => project.prepare_radiation_export(
                &view.detail["source"], &view.detail["pin"], frequency, theta,
            ),
        };
        match prepared
        {
            Ok(prepared) =>
            {
                let request = Uuid::new_v4();
                view.export.pending = Some(request);
                view.export.notice = Some(("결과와 당시 조건을 저장할 외부 경로를 선택하세요.".to_owned(), false));
                Some((request, prepared))
            }
            Err(error) =>
            {
                view.export.notice = Some((error.to_string(), true));
                None
            }
        }
    }).flatten();
    cx.notify();
    let Some((request, prepared)) = pending else
    {
        return;
    };
    let chooser = cx.prompt_for_new_path(Path::new(""), Some(prepared.file_name()));
    cx.spawn(async move |entity, cx| {
        let choice = chooser.await;
        let current = entity.update(cx, |workspace, cx|
        {
            let current = workspace.update_results(|view, _|
            {
                if view.export.pending != Some(request)
                {
                    return false;
                }
                if !ExportView::matches_selection(kind, view)
                {
                    view.export.reset();
                    return false;
                }
                true
            }).unwrap_or(false);
            cx.notify();
            current
        }).unwrap_or(false);
        if !current
        {
            return;
        }
        let (message, failed) = match choice
        {
            Ok(Ok(Some(path))) => cx.background_executor().spawn(async move {
                match prepared.save_to(&path)
                {
                    Ok(conditions) => (format!("결과와 당시 조건을 저장했습니다. {} · {}",
                        path.display(), conditions.file_name().unwrap_or_default().to_string_lossy()), false),
                    Err(error) => (error.to_string(), true),
                }
            }).await,
            Ok(Ok(None)) => ("내보내기를 취소했습니다.".to_owned(), false),
            Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"), true),
            Err(_) => ("저장 경로 선택이 닫혔습니다.".to_owned(), false),
        };
        let _ = entity.update(cx, |workspace, cx| {
            workspace.update_results(|view, _| {
                if view.export.pending == Some(request)
                {
                    view.export.pending = None;
                    view.export.notice = Some((message, failed));
                }
            });
            cx.notify();
        });
    }).detach();
}
