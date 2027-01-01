//! @brief 검증한 ZIP과 새 복원 위치를 묶어 검토한 뒤 같은 바이트를 복원한다.

use super::{ReviewSession, Studio, display_path, label, section_title};
use crate::workspace::dialog_control;
use gpui::{ClickEvent, Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use tracewave_core::{DesktopRecoveryPreview, Error, Result, restore_project_archive, review_archive_for_restore, review_project_archive};

const OMITTED_ROWS: usize = 32;

#[derive(Clone, Copy)]
pub(super) enum ArchivePick
{
    File,
    Parent,
}

struct ArchiveTarget
{
    path: PathBuf,
    review_hash: String,
}

struct ArchiveReview
{
    path: PathBuf,
    summary: Value,
    target: Option<ArchiveTarget>,
}

impl ArchiveReview
{
    fn read(path: PathBuf) -> Result<Self>
    {
        let summary = review_project_archive(&path)?;
        Ok(Self { path, summary, target: None })
    }

    /// @brief ZIP에서 확인한 기존 폴더 이름과 선택한 상위 위치를 검토 해시에 고정한다.
    fn review_target(&self, parent: &Path) -> Result<ArchiveTarget>
    {
        let leaf = self.summary["path"].as_str().and_then(|path| path.rsplit('/').next())
            .ok_or(Error::Integrity("보존 ZIP에 원래 프로젝트 폴더 이름이 없습니다."))?;
        let destination = parent.join(leaf);
        let summary = review_archive_for_restore(&self.path, &destination)?;
        if summary["archive_sha256"] != self.summary["archive_sha256"]
        {
            return Err(Error::Conflict("ZIP 바이트가 바뀌었습니다. 파일을 다시 선택하십시오."));
        }
        let review_hash = summary["review_hash"].as_str().ok_or(Error::Integrity("복원 검토의 해시가 없습니다."))?.to_owned();
        let path = summary["target_project"].as_str().map(PathBuf::from)
            .ok_or(Error::Integrity("검토한 복원 경로가 없습니다."))?;
        Ok(ArchiveTarget { path, review_hash })
    }
}

pub(super) struct ArchiveRecovery
{
    pick: Option<ArchivePick>,
    file_focus: FocusHandle,
    parent_focus: FocusHandle,
    restore_focus: FocusHandle,
    report: Option<ArchiveReview>,
}

impl ArchiveRecovery
{
    pub(super) fn new(cx: &mut Context<Studio>) -> Self
    {
        Self {
            pick: None,
            file_focus: cx.focus_handle().tab_index(7).tab_stop(true),
            parent_focus: cx.focus_handle().tab_index(8).tab_stop(true),
            restore_focus: cx.focus_handle().tab_index(9).tab_stop(true),
            report: None,
        }
    }

    pub(super) fn picks_archive(&self) -> bool
    {
        matches!(self.pick, Some(ArchivePick::File))
    }

    pub(super) fn picker_prompt(&self) -> Option<&'static str>
    {
        self.pick.map(|pick| match pick
        {
            ArchivePick::File => "검토할 보존 ZIP 선택",
            ArchivePick::Parent => "복원할 프로젝트의 상위 폴더 선택",
        })
    }

    pub(super) fn take_pick(&mut self) -> Option<ArchivePick>
    {
        self.pick.take()
    }

    pub(super) fn clear(&mut self)
    {
        self.report = None;
    }

    pub(super) fn controls(&self, actions: Div, session: Uuid, cx: &mut Context<Studio>) -> Div
    {
        actions.child(dialog_control("recovery-archive-file", "보존 ZIP 선택", 7).track_focus(&self.file_focus)
            .on_click(cx.listener(|studio, event, window, cx| studio.pick_archive_path(event, ArchivePick::File, window, cx))))
            .when(self.report.is_some(), |actions| actions.child(
                dialog_control("recovery-archive-parent", "복원 위치 선택", 8).track_focus(&self.parent_focus)
                    .on_click(cx.listener(|studio, event, window, cx| studio.pick_archive_path(event, ArchivePick::Parent, window, cx)))))
            .when(self.report.as_ref().is_some_and(|review| review.target.is_some()), |actions| actions.child(
                dialog_control("recovery-archive-restore", "검토한 ZIP 복원", 9).track_focus(&self.restore_focus)
                    .on_click(cx.listener(move |studio, _, window, cx|
                    {
                        studio.restore_reviewed_archive(session, window, cx);
                    }))))
    }

    pub(super) fn render(&self) -> Option<Div>
    {
        let review = self.report.as_ref()?;
        let summary = &review.summary;
        let omitted = summary["omitted"].as_array().map_or(&[][..], Vec::as_slice);
        let omissions = if omitted.len() > OMITTED_ROWS
        {
            format!("ZIP에 포함되지 않은 원문 {}건 · 앞 {OMITTED_ROWS}건 표시", omitted.len())
        }
        else
        {
            format!("ZIP에 포함되지 않은 원문 {}건", omitted.len())
        };
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(section_title("보존 ZIP 검토"))
            .child(label("recovery-archive-path", display_path(&review.path)))
            .child(label("recovery-archive-sha", format!("ZIP SHA-256 {}", text(&summary["archive_sha256"]))))
            .child(label("recovery-archive-head", format!("현재 개정 {}", text(&summary["revision_id"]))))
            .child(label("recovery-archive-saved", format!("저장 개정 {}", text(&summary["saved_revision"]))))
            .child(label("recovery-archive-counts", format!("개정 {}건 · 편집 명령 {}건 · 스냅샷 {}건",
                summary["revision_count"], summary["command_count"], summary["snapshot_count"])))
            .child(label("recovery-archive-work-scope", "해석 실행 기록과 작업자 산출물은 원래 프로젝트에서 확인하십시오.".to_owned()))
            .when_some(review.target.as_ref(), |panel, target| panel.child(
                label("recovery-archive-target", format!("복원 위치 {}", display_path(&target.path))))
                .child(label("recovery-archive-review-hash", format!("복원 검토 SHA-256 {}", target.review_hash))))
            .child(label("recovery-archive-omissions", omissions));
        Some(panel.when(!omitted.is_empty(), |panel| panel.child(div().id("recovery-archive-sources")
            .accessibility_id("recovery-archive-sources").role(Role::Group).aria_label("보존 ZIP의 원문 범위")
            .min_w_0().flex().flex_col()
            .child(label("recovery-archive-source-limit",
                "제외되거나 누락된 원문은 원래 출처에서 다시 확보해야 합니다.".to_owned()))
            .children(omitted.iter().take(OMITTED_ROWS).enumerate().map(|(index, item)| {
                let description = match item["reason"].as_str()
                {
                    Some("external_reference") => "외부 참조",
                    Some("source_omitted") => "발행 시 제외",
                    Some("missing") => "원문 누락",
                    _ => text(&item["reason"]),
                };
                let line = format!("{description} · {}", text(&item["reference"]["uri"]));
                div().p_2().border_b_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("recovery-archive-source-{index}"), line))
            })))))
    }
}

impl Studio
{
    fn pick_archive_path(&mut self, event: &ClickEvent, pick: ArchivePick, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        if let Some(view) = &mut self.recovery
        {
            view.archive.pick = Some(pick);
            self.choose_project(event, window, cx);
        }
    }

    /// @brief 선택 취소에서 초점을 돌려주고 ZIP과 대상 경로의 검증은 백그라운드로 넘긴다.
    pub(super) fn read_archive_selection(&mut self, chosen: std::result::Result<Option<PathBuf>, String>,
        pick: ArchivePick, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>)
    {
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
        let Some(view) = &mut self.recovery else
        {
            return;
        };
        let mut previous = view.archive.report.take();
        // 파일이나 목적지를 새로 검토하면 이전 승인 단추와 초점 요청을 만료시킨다.
        view.session = ReviewSession::new();
        let session = view.session.id;
        let focus = focus.clone();
        view.loading = true;
        cx.spawn_in(window, async move |entity, cx| {
            let (report, error) = cx.background_executor().spawn(async move {
                match pick
                {
                    ArchivePick::File => match ArchiveReview::read(path)
                    {
                        Ok(report) => (Some(report), None),
                        Err(error) => (None, Some(error)),
                    },
                    ArchivePick::Parent =>
                    {
                        let Some(review) = &mut previous else
                        {
                            return (None, Some(Error::Conflict("검토한 보존 ZIP을 먼저 선택하십시오.")));
                        };
                        review.target = None;
                        let error = review.review_target(&path).map(|target| review.target = Some(target)).err();
                        (previous, error)
                    }
                }
            }).await;
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| {
                    let Some(view) = studio.recovery.as_mut().filter(|view| view.session.id == session) else
                    {
                        return;
                    };
                    view.loading = false;
                    view.archive.report = report;
                    studio.error = error.map(|error| error.to_string());
                    focus.focus(window, cx);
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 검토 당시의 ZIP과 복원 위치가 일치할 때만 새 프로젝트를 열어 보여준다.
    fn restore_reviewed_archive(&mut self, session: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project
        {
            return;
        }
        let Some(view) = self.recovery.as_mut().filter(|view| view.session.id == session && !view.loading && !view.publishing) else
        {
            return;
        };
        let Some(review) = &view.archive.report else
        {
            return;
        };
        let Some(target) = &review.target else
        {
            return;
        };
        let (archive, path, hash) = (review.path.clone(), target.path.clone(), target.review_hash.clone());
        let focus = view.archive.restore_focus.clone();
        view.publishing = true;
        self.error = None;
        cx.spawn_in(window, async move |entity, cx| {
            let result = cx.background_executor().spawn(async move {
                let summary = restore_project_archive(&archive, &path, &hash)?;
                let preview = (summary["revision_id"] != summary["saved_revision"])
                    .then(|| DesktopRecoveryPreview::read(&path));
                Ok((path, preview))
            }).await;
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| {
                    match result
                    {
                        Ok((path, Some(preview))) =>
                        {
                            if let Some(view) = &mut studio.recovery
                            {
                                view.publishing = false;
                                view.archive.clear();
                                if let Err(error) = view.session.compare_restored(path, preview)
                                {
                                    studio.error = Some(format!("ZIP을 복원했지만 저장본을 확인할 수 없습니다. {error}"));
                                    view.refresh.focus(window, cx);
                                }
                                else
                                {
                                    view.pick.focus(window, cx);
                                }
                                cx.notify();
                            }
                        }
                        other => studio.finish_recovery_copy(other.map(|(path, _)| path), None, &focus, window, cx),
                    }
                });
            });
        }).detach();
        cx.notify();
    }
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("기록 없음")
}
