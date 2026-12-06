//! @brief 시작 화면에서 정상 저장본과 등록된 미저장 후보를 읽기 전용으로 비교한다.

use gpui::{ClickEvent, Context, Div, FocusHandle, Role, Window, div, prelude::*, relative, rgb};
use std::path::PathBuf;
use tracewave_core::{DesktopRecoveryCandidate, DesktopRecoveryPreview};
use uuid::Uuid;

use crate::{Studio, recent_projects::display_path, workspace::{control, label, section_title}};

pub(super) struct RecoveryView
{
    session: Uuid,
    pick: FocusHandle,
    loading: bool,
    report: Option<(PathBuf, DesktopRecoveryPreview)>,
}

impl RecoveryView
{
    fn new(cx: &mut Context<Studio>) -> Self
    {
        Self { session: Uuid::new_v4(), pick: cx.focus_handle().tab_index(6).tab_stop(true), loading: false, report: None }
    }

    /// @brief 두 개정의 기록과 실제로 다른 수량을 나란히 표시한다.
    pub(super) fn render(&self, cx: &mut Context<Studio>) -> Div
    {
        let panel = div().w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .child(section_title("저장본과 복구 후보"))
            .child(div().flex().flex_wrap().gap_2()
                .when(!self.loading, |actions| actions.child(
                    control("recovery-select-project", "프로젝트 폴더 선택", 6).track_focus(&self.pick)
                        .on_click(cx.listener(Studio::choose_project))))
                .child(control("recovery-close", "닫기", 7).on_click(cx.listener(Studio::close_recovery))));
        if self.loading
        {
            return panel.child(status("저장 개정 확인 중"));
        }
        let Some((path, report)) = &self.report else
        {
            return panel.child(status("비교할 프로젝트 폴더를 선택하십시오."));
        };
        let saved = &report.saved;
        let extension = match &report.candidate
        {
            DesktopRecoveryCandidate::Absent => ("없음".to_owned(), "기록 없음", None),
            DesktopRecoveryCandidate::Unreadable {id, error} => (id.to_string(), "확인 실패", Some(error)),
            DesktopRecoveryCandidate::Verified { revision, .. } =>
                (revision.id.to_string(), revision.modified_at.as_deref().unwrap_or("기록 없음"), None),
        };
        let rows = div().id("recovery-comparison").flex().flex_col().gap_1().min_h_0().overflow_y_scroll()
            .child(div().id("recovery-columns").accessibility_id("recovery-columns").role(Role::Group)
                .aria_label("항목, 정상 저장본, 복구 후보").p_2().bg(rgb(0xe8eff7))
                .child(columns("항목", "정상 저장본", "복구 후보")))
            .child(compare_row("recovery-revisions", "입력 개정", &saved.id.to_string(), &extension.0))
            .child(compare_row("recovery-times", "개정 시각", saved.modified_at.as_deref().unwrap_or("기록 없음"), extension.1));
        let panel = panel.child(label("recovery-project", saved.name.clone())).child(label("recovery-path", display_path(path)))
            .when_some(extension.2, |panel, error| panel.child(div().id("recovery-candidate-error")
                .accessibility_id("recovery-candidate-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())));
        match &report.candidate
        {
            DesktopRecoveryCandidate::Verified { revision, changes, count } =>
            {
                let rows = rows.child(compare_row("recovery-names", "프로젝트 이름", &saved.name, &revision.name))
                    .children(changes.iter().enumerate().map(|(index, row)|
                        compare_row(format!("recovery-change-{index}"), &row.field, &row.saved, &row.candidate)));
                let summary = if *count > changes.len()
                {
                    format!("차이 {count}건 · 앞 {}건 표시", changes.len())
                }
                else
                {
                    format!("차이 {count}건")
                };
                panel.child(status(&summary)).child(rows)
            }
            DesktopRecoveryCandidate::Absent => panel.child(status("등록된 미저장 개정이 없습니다.")).child(rows),
            DesktopRecoveryCandidate::Unreadable { .. } => panel.child(rows),
        }
    }
}

impl Studio
{
    /// @brief 시작 화면에서 비교할 폴더를 선택할 수 있도록 복구 조회를 연다.
    pub(super) fn begin_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some()
        {
            return;
        }
        let recovery = RecoveryView::new(cx);
        recovery.pick.focus(window, cx);
        self.recovery = Some(recovery);
        self.error = None;
        cx.notify();
    }

    /// @brief 선택을 취소하면 저장본에 접근하지 않고 같은 단추로 돌아간다.
    pub(super) fn read_recovery_selection(&mut self, chosen: Result<Option<PathBuf>, String>, focus: &FocusHandle,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = &mut self.recovery else
        {
            return;
        };
        let path = match chosen
        {
            Ok(Some(path)) => path,
            other =>
            {
                self.error = other.err();
                focus.focus(window, cx);
                cx.notify();
                return;
            }
        };
        recovery.loading = true;
        recovery.report = None;
        let session = recovery.session;
        cx.spawn_in(window, async move |entity, cx| {
            let (path, result) = cx.background_executor().spawn(async move {
                let result = DesktopRecoveryPreview::read(&path);
                (path, result)
            }).await;
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| {
                    let Some(recovery) = studio.recovery.as_mut().filter(|view| view.session == session) else
                    {
                        return;
                    };
                    recovery.loading = false;
                    recovery.pick.focus(window, cx);
                    match result
                    {
                        Ok(report) => recovery.report = Some((path, report)),
                        Err(error) => studio.error = Some(format!("저장본을 확인할 수 없습니다. {error}")),
                    }
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }

    fn close_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        self.recovery = None;
        self.error = None;
        self.recovery_button.focus(window, cx);
        cx.notify();
    }
}

fn columns(field: &str, saved: &str, candidate: &str) -> Div
{
    div().w_full().flex().items_start().gap_2()
        .child(div().w(relative(0.25)).min_w_0().child(field.to_owned()))
        .child(div().w(relative(0.36)).min_w_0().child(saved.to_owned()))
        .child(div().flex_1().min_w_0().child(candidate.to_owned()))
}

fn compare_row(id: impl Into<gpui::SharedString>, field: &str, saved: &str, candidate: &str) -> gpui::Stateful<Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Group)
        .aria_label(format!("{field} · 정상 저장본 {saved} · 복구 후보 {candidate}"))
        .p_2().border_1().border_color(rgb(0xd0d8e3)).child(columns(field, saved, candidate))
}

fn status(text: &str) -> gpui::Stateful<Div>
{
    div().id("recovery-status").accessibility_id("recovery-status").role(Role::Status)
        .aria_label(text.to_owned()).child(text.to_owned())
}
