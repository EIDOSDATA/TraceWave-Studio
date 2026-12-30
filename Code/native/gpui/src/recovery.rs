//! @brief 시작 화면에서 정상 저장본과 등록된 미저장 후보를 읽기 전용으로 비교한다.

use gpui::{ClickEvent, Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use std::path::PathBuf;
use tracewave_core::{DesktopRecoveryCandidate, DesktopRecoveryJob, DesktopRecoveryPreview};
use uuid::Uuid;

use crate::{Studio, project_open_error, recent_projects::display_path, workspace::{Workspace, control, job_state_label, label, section_title}};

mod archive;
mod authority;
mod comparison;
mod layout;
#[cfg(test)]
mod tests;
use archive::ArchiveRecovery;
pub(crate) use authority::{EditAuthority, ReceiptProject};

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
    comparison: FocusHandle,
    scroll: gpui::ScrollHandle,
    original: FocusHandle,
    saved_copy: FocusHandle,
    copy: FocusHandle,
    authority_focus: FocusHandle,
    picking_target: Option<RecoveryCopy>,
    archive: ArchiveRecovery,
    loading: bool,
    publishing: bool,
    report: Option<(PathBuf, DesktopRecoveryPreview)>,
    retry_path: Option<PathBuf>,
}

impl RecoveryView
{
    fn new(cx: &mut Context<Studio>) -> Self
    {
        Self { session: Uuid::new_v4(), pick: cx.focus_handle().tab_index(6).tab_stop(true),
            refresh: cx.focus_handle().tab_index(10).tab_stop(true),
            authority_focus: cx.focus_handle().tab_index(11).tab_stop(true),
            comparison: cx.focus_handle().tab_index(12).tab_stop(true),
            scroll: gpui::ScrollHandle::new(),
            original: cx.focus_handle().tab_index(13).tab_stop(true),
            saved_copy: cx.focus_handle().tab_index(13).tab_stop(true),
            copy: cx.focus_handle().tab_index(14).tab_stop(true), picking_target: None,
            archive: ArchiveRecovery::new(cx), loading: false, publishing: false, report: None, retry_path: None }
    }

    /// @brief 검증되지 않은 비교와 게시 명령을 함께 지우고 같은 폴더를 다시 읽을 경로만 보존한다.
    fn discard_comparison(&mut self, window: &mut Window, cx: &mut Context<Studio>)
    {
        self.retry_path = self.report.take().map(|(path, _)| path);
        self.scroll.set_offset(Default::default());
        self.refresh.focus(window, cx);
    }

    /// @brief 보존 ZIP을 선택하면 이전 프로젝트의 다시 읽기 경로도 사라진다.
    fn review_path(&self) -> Option<&PathBuf>
    {
        self.report.as_ref().map(|(path, _)| path).or(self.retry_path.as_ref())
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

    /// @brief 검토한 경로에 사본을 게시하는 동안에만 창 종료를 보류한다.
    pub(super) fn publishing(&self) -> bool
    {
        self.publishing
    }
}

impl Studio
{
    /// @brief 시작 화면에서 비교할 폴더를 선택할 수 있도록 복구 조회를 연다.
    pub(super) fn begin_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some() || self.new_project.is_some() || self.recovery.is_some()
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
        if let Some(path) = self.recovery.as_ref().and_then(RecoveryView::review_path)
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
        if recovery.loading || recovery.publishing
        {
            return;
        }
        recovery.scroll.set_offset(Default::default());
        recovery.loading = true;
        recovery.report = None;
        recovery.retry_path = None;
        recovery.session = Uuid::new_v4();
        self.authority = None;
        recovery.archive.clear();
        self.error = None;
        let session = recovery.session;
        cx.spawn_in(window, async move |entity, cx|
        {
            let (path, result) = cx.background_executor().spawn(async move
            {
                let result = DesktopRecoveryPreview::read(&path);
                (path, result)
            }).await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |studio, cx|
                {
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
                            recovery.retry_path = Some(path);
                            recovery.refresh.focus(window, cx);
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
                if let Some(recovery) = self.recovery.as_mut()
                {
                    recovery.discard_comparison(window, cx);
                }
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
        if recovery.loading || recovery.publishing
        {
            return;
        }
        recovery.publishing = true;
        let focus = match selection
        {
            RecoveryCopy::Candidate => recovery.copy.clone(),
            RecoveryCopy::Saved => recovery.saved_copy.clone(),
        };
        cx.spawn_in(window, async move |entity, cx|
        {
            let (result, rechecked) = cx.background_executor().spawn(async move
            {
                let result = match selection
                {
                    RecoveryCopy::Candidate => report.publish_candidate(&source, &parent),
                    RecoveryCopy::Saved => report.publish_saved(&source, &parent),
                };
                // 원본 검증 오류는 재검토를 요구한다. 대상 위치만 충돌하면 다시 검증한 비교로 재시도한다.
                let rechecked = match &result
                {
                    Ok(_) | Err(tracewave_core::Error::Integrity(_)) => None,
                    Err(_) => DesktopRecoveryPreview::read(&source).ok().filter(|current|
                    {
                        current.saved == report.saved && current.candidate == report.candidate
                            && comparison::Choice::from_report(current) == comparison::Choice::from_report(&report)
                    }),
                };
                (result, rechecked)
            }).await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |studio, cx| studio.finish_recovery_copy(result, rechecked, &focus, window, cx));
            });
        }).detach();
        cx.notify();
    }

    /// @brief 사본의 저장 개정이 게시된 뒤 같은 편집 흐름으로 진입한다.
    fn finish_recovery_copy(&mut self, result: tracewave_core::Result<PathBuf>, rechecked: Option<DesktopRecoveryPreview>,
        focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>)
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
                    recovery.session = Uuid::new_v4();
                    if let (Some(current), Some((_, report))) = (rechecked, &mut recovery.report)
                    {
                        *report = current;
                        focus.focus(window, cx);
                    }
                    else if recovery.report.is_some()
                    {
                        recovery.discard_comparison(window, cx);
                    }
                    else
                    {
                        focus.focus(window, cx);
                    }
                }
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// @brief 닫기와 Esc는 원본을 바꾸지 않고 호출한 명령에 초점을 돌려준다.
    fn close_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
