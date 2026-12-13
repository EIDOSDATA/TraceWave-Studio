//! @brief 시작 화면에서 정상 저장본과 등록된 미저장 후보를 읽기 전용으로 비교한다.

use gpui::{ClickEvent, Context, Div, FocusHandle, Role, Window, div, prelude::*, relative, rgb};
use std::path::PathBuf;
use tracewave_core::{DesktopRecoveryCandidate, DesktopRecoveryJob, DesktopRecoveryPreview};
use uuid::Uuid;

use crate::{Studio, project_open_error, recent_projects::display_path, workspace::{Workspace, control, job_state_label, label, section_title}};

mod archive;
mod authority;
use archive::ArchiveRecovery;

#[derive(Clone, Copy)]
enum RecoveryCopy
{
    Candidate,
    Saved,
}

pub(super) struct RecoveryView
{
    session: Uuid,
    pick: FocusHandle,
    refresh: FocusHandle,
    original: FocusHandle,
    saved_copy: FocusHandle,
    copy: FocusHandle,
    authority_focus: FocusHandle,
    authority: Option<authority::EditAuthority>,
    picking_target: Option<RecoveryCopy>,
    archive: ArchiveRecovery,
    loading: bool,
    publishing: bool,
    report: Option<(PathBuf, DesktopRecoveryPreview)>,
}

impl RecoveryView
{
    fn new(cx: &mut Context<Studio>) -> Self
    {
        Self { session: Uuid::new_v4(), pick: cx.focus_handle().tab_index(6).tab_stop(true),
            refresh: cx.focus_handle().tab_index(7).tab_stop(true), original: cx.focus_handle().tab_index(8).tab_stop(true),
            saved_copy: cx.focus_handle().tab_index(8).tab_stop(true),
            copy: cx.focus_handle().tab_index(9).tab_stop(true), picking_target: None,
            authority_focus: cx.focus_handle().tab_index(10).tab_stop(true), authority: None,
            archive: ArchiveRecovery::new(cx), loading: false, publishing: false, report: None }
    }

    pub(super) fn picks_archive(&self) -> bool
    {
        self.archive.picks_archive()
    }

    pub(super) fn picker_prompt(&self) -> &'static str
    {
        if let Some(prompt) = self.archive.picker_prompt()
        {
            return prompt;
        }
        match self.picking_target
        {
            Some(RecoveryCopy::Candidate) => "복구 사본을 만들 상위 폴더 선택",
            Some(RecoveryCopy::Saved) => "정상 저장본 사본을 만들 상위 폴더 선택",
            None => "복구 후보를 확인할 프로젝트 폴더 선택",
        }
    }

    /// @brief 영수증을 대조하는 동안 시작 화면의 편집과 단축키를 잠시 분리한다.
    pub(super) fn verifying_request(&self) -> bool
    {
        self.authority.is_some() && self.report.is_some()
    }

    /// @brief 두 개정의 기록과 실제로 다른 수량을 나란히 표시한다.
    pub(super) fn render(&self, cx: &mut Context<Studio>) -> Div
    {
        let mut panel = div().w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .child(section_title("저장본과 복구 후보"));
        if let (Some(view), Some((path, _))) = (&self.authority, &self.report)
        {
            return view.render(path, cx);
        }
        if self.publishing
        {
            return panel.child(status("복구 사본 저장 중"));
        }
        let ready = self.report.as_ref().map(|(_, report)| report)
            .filter(|report| report.work.as_ref().is_ok_and(|work| !work.has_unfinished_work()));
        let can_open_original = ready.is_some_and(|report| matches!(report.candidate, DesktopRecoveryCandidate::Absent));
        let can_copy_saved = ready.is_some_and(|report| !matches!(report.candidate, DesktopRecoveryCandidate::Absent));
        let can_copy = ready.is_some_and(|report| matches!(report.candidate, DesktopRecoveryCandidate::Verified { .. }));
        panel = panel.child(div().flex().flex_wrap().gap_2()
            .when(!self.loading, |actions| actions.child(
                control("recovery-select-project", "프로젝트 폴더 선택", 6).track_focus(&self.pick)
                    .on_click(cx.listener(Studio::choose_project))))
            .when(self.report.is_some(), |actions| actions.child(
                control("recovery-refresh", "다시 읽기", 7).track_focus(&self.refresh)
                    .on_click(cx.listener(Studio::refresh_recovery))))
            .when(can_open_original, |actions| actions.child(
                control("recovery-open-original", "원본 열기", 8).track_focus(&self.original)
                    .on_click(cx.listener(Studio::open_recovery_original))))
            .when(can_copy_saved, |actions| actions
                .child(control("recovery-copy-saved", "정상 저장본 사본 열기", 8).track_focus(&self.saved_copy)
                    .on_click(cx.listener(|studio, event, window, cx|
                        studio.choose_recovery_destination(event, RecoveryCopy::Saved, window, cx)))))
            .when(can_copy, |actions| actions
                .child(control("recovery-copy-candidate", "복구 사본 만들어 열기", 9).track_focus(&self.copy)
                    .on_click(cx.listener(|studio, event, window, cx|
                        studio.choose_recovery_destination(event, RecoveryCopy::Candidate, window, cx)))))
            .when(self.report.is_some(), |actions| actions.child(control("recovery-edit-authority","편집·작업·발행 영수증 확인",10)
                .track_focus(&self.authority_focus).on_click(cx.listener(|studio, _, window, cx| studio.open_edit_authority(window,cx)))))
            .when(!self.loading, |actions| self.archive.controls(actions, cx))
            .child(control("recovery-close", "닫기", 13).on_click(cx.listener(Studio::close_recovery))));
        if self.loading
        {
            return panel.child(status("복구 자료 확인 중"));
        }
        if let Some(archive) = self.archive.render()
        {
            return panel.child(archive);
        }
        let Some((path, report)) = &self.report else
        {
            return panel.child(status("비교할 프로젝트 폴더나 복원할 보존 ZIP을 선택하십시오."));
        };
        let saved = &report.saved;
        let extension = match &report.candidate
        {
            DesktopRecoveryCandidate::Absent => ("없음".to_owned(), "기록 없음", None),
            DesktopRecoveryCandidate::Unreadable {id, error} => (id.to_string(), "확인 실패", Some(error)),
            DesktopRecoveryCandidate::Verified { revision, .. } =>
                (revision.id.to_string(), revision.modified_at.as_deref().unwrap_or("기록 없음"), None),
        };
        let mut rows = div().id("recovery-comparison").flex().flex_col().gap_1().min_h_0().overflow_y_scroll()
            .child(div().id("recovery-columns").accessibility_id("recovery-columns").role(Role::Group)
                .aria_label("항목, 정상 저장본, 복구 후보").p_2().bg(rgb(0xe8eff7))
                .child(columns("항목", "정상 저장본", "복구 후보")))
            .child(compare_row("recovery-revisions", "입력 개정", &saved.id.to_string(), &extension.0))
            .child(compare_row("recovery-times", "개정 시각", saved.modified_at.as_deref().unwrap_or("기록 없음"), extension.1));
        panel = panel.child(label("recovery-project", saved.name.clone())).child(label("recovery-path", display_path(path)))
            .when_some(extension.2, |panel, error| panel.child(alert("recovery-candidate-error", error.clone())));
        match &report.work
        {
            Ok(work) =>
            {
                let saved_job = recorded_job(work.saved_job.as_ref());
                let candidate_job = if matches!(report.candidate, DesktopRecoveryCandidate::Absent)
                {
                    "해당 없음".to_owned()
                }
                else
                {
                    recorded_job(work.candidate_job.as_ref())
                };
                rows = rows.child(compare_row("recovery-work", "개정의 작업 기록", &saved_job, &candidate_job));
                panel = panel.child(label("recovery-work-source", format!("작업 기록 조회 · {} · 로컬 프로젝트",
                    work.observed_at)));
                if work.has_unfinished_work()
                {
                    panel = panel.child(alert("recovery-work-unfinished", format!(
                        "종료 상태 확인 필요 · 작업 {}건 · 격자 연구 {}건 · 설계 탐색 {}건. 종료 후 다시 읽으십시오.",
                        work.unfinished_jobs, work.unfinished_studies, work.unfinished_sweeps)));
                }
            }
            Err(error) =>
            {
                panel = panel.child(alert("recovery-work-error", format!("작업 기록을 확인할 수 없습니다. {error}")));
            }
        }
        match &report.candidate
        {
            DesktopRecoveryCandidate::Verified { changes, count, .. } =>
            {
                let rows = rows.children(changes.iter().enumerate().map(|(index, row)|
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
                    .when(can_copy, |panel| panel.child(label("recovery-copy-location",
                        "선택한 상위 폴더에 원본과 같은 폴더 이름으로 사본을 만듭니다. 정상 저장본 사본의 실행 취소와 다시 실행은 새로 시작합니다.".to_owned())))
            }
            DesktopRecoveryCandidate::Absent => panel.child(status("등록된 미저장 개정이 없습니다.")).child(rows),
            DesktopRecoveryCandidate::Unreadable { .. } => panel.child(rows)
                .when(can_copy_saved, |panel| panel.child(label("recovery-quarantine-description",
                    "정상 저장본 사본에 손상 개정 기록을 따로 보존합니다. 실행 취소와 다시 실행은 새로 시작합니다.".to_owned()))),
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
        if let Some(pick) = recovery.archive.take_pick()
        {
            self.read_archive_selection(chosen, pick, focus, window, cx);
            return;
        }
        if let Some(selection) = recovery.picking_target.take()
        {
            match chosen
            {
                Ok(Some(parent)) => self.publish_recovery_copy(parent, selection, window, cx),
                other =>
                {
                    self.error = other.err();
                    focus.focus(window, cx);
                    cx.notify();
                }
            }
            return;
        }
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
        self.load_recovery_report(path, false, window, cx);
    }

    /// @brief 원본에 쓰지 않고 선택한 프로젝트의 최신 기록을 다시 읽는다.
    fn refresh_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        if let Some((path, _)) = self.recovery.as_ref().and_then(|view| view.report.as_ref())
        {
            self.load_recovery_report(path.clone(), true, window, cx);
        }
    }

    fn load_recovery_report(&mut self, path: PathBuf, refresh: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = &mut self.recovery else
        {
            return;
        };
        recovery.loading = true;
        recovery.report = None;
        recovery.authority = None;
        recovery.archive.clear();
        self.error = None;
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
                    match result
                    {
                        Ok(report) =>
                        {
                            recovery.report = Some((path, report));
                            let focus = if refresh { &recovery.refresh } else { &recovery.pick };
                            focus.focus(window, cx);
                        }
                        Err(error) =>
                        {
                            studio.error = Some(format!("저장본을 확인할 수 없습니다. {error}"));
                            recovery.pick.focus(window, cx);
                        }
                    }
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 검토한 정상 저장 개정을 확인한 기록자로 본창을 연다.
    fn open_recovery_original(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        let Some(view) = &self.recovery else
        {
            return;
        };
        let Some((path, report)) = &view.report else
        {
            return;
        };
        let path = path.clone();
        match report.open_original(&path).and_then(|project| Workspace::from_project(project, None))
        {
            Ok(workspace) =>
            {
                self.recovery = None;
                self.activate_project_workspace(&path, workspace, window, cx);
            }
            Err(error) =>
            {
                self.error = Some(project_open_error(&path, error));
                view.original.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// @brief 검토한 개정의 독립 사본을 만들 상위 폴더를 지정한다.
    fn choose_recovery_destination(&mut self, event: &ClickEvent, selection: RecoveryCopy, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        if let Some(recovery) = &mut self.recovery
        {
            recovery.picking_target = Some(selection);
            self.choose_project(event, window, cx);
        }
    }

    fn publish_recovery_copy(&mut self, parent: PathBuf, selection: RecoveryCopy, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = &mut self.recovery else
        {
            return;
        };
        let Some((source, report)) = recovery.report.clone() else
        {
            return;
        };
        recovery.publishing = true;
        let focus = match selection
        {
            RecoveryCopy::Candidate => recovery.copy.clone(),
            RecoveryCopy::Saved => recovery.saved_copy.clone(),
        };
        cx.spawn_in(window, async move |entity, cx| {
            let result = cx.background_executor().spawn(async move {
                match selection
                {
                    RecoveryCopy::Candidate => report.publish_candidate(&source, &parent),
                    RecoveryCopy::Saved => report.publish_saved(&source, &parent),
                }
            }).await;
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| studio.finish_recovery_copy(result, &focus, window, cx));
            });
        }).detach();
        cx.notify();
    }

    /// @brief 사본의 저장 개정이 게시된 뒤 같은 편집 흐름으로 진입한다.
    fn finish_recovery_copy(&mut self, result: tracewave_core::Result<PathBuf>, focus: &FocusHandle, window: &mut Window,
        cx: &mut Context<Self>)
    {
        match result
        {
            Ok(path) =>
            {
                self.recovery = None;
                if let Err(error) = self.open_selected_project(&path, window, cx)
                {
                    self.error = Some(format!("복구 사본을 저장했습니다. {error}"));
                    self.project_button.focus(window, cx);
                }
            }
            Err(error) =>
            {
                if let Some(recovery) = &mut self.recovery
                {
                    recovery.publishing = false;
                    focus.focus(window, cx);
                }
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn close_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.recovery.as_ref().is_some_and(|view| view.publishing)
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

fn recorded_job(job: Option<&DesktopRecoveryJob>) -> String
{
    let Some(job) = job else
    {
        return "연결된 작업 기록 없음".to_owned();
    };
    let mut text = format!("{} · {}", job.title, job_state_label(Some(&job.state)));
    if let Some(utc) = &job.recorded_at
    {
        text.push_str(&format!(" · {utc}"));
    }
    if let Some(pid) = job.process_id
    {
        text.push_str(&format!(" · 작업자 PID {pid}"));
    }
    if job.termination_confirmed
    {
        text.push_str(" · 프로세스 종료 확인");
    }
    else if job.process_id.is_some()
    {
        text.push_str(" · 종료 확인 기록 없음");
    }
    text
}

fn alert(id: &'static str, message: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
}

fn status(text: &str) -> gpui::Stateful<Div>
{
    div().id("recovery-status").accessibility_id("recovery-status").role(Role::Status)
        .aria_label(text.to_owned()).child(text.to_owned())
}
