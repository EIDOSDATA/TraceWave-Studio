//! @brief 사용자 경로의 초안, 연결 검사와 저장 순서를 제어한다.

use std::path::{Path, PathBuf};

use gpui::{Context, Div, PathPromptOptions, Role, Window, div, prelude::*};
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

use super::EnvironmentView;
use crate::recent_projects::{display_path, settings_directory};
use crate::workspace::{control, label, named_control, section_title};

/// @brief 저장한 사용자 경로로 본창이 새 작업을 시작하도록 설정한다.
pub(crate) fn initialize_paths()
{
    if let Some(directory) = settings_directory()
        && let Ok(paths) = DesktopRuntimePaths::read_saved(&directory)
    {
        paths.apply_to_desktop();
    }
}

pub(super) struct Editor
{
    directory: Option<PathBuf>,
    saved: Option<DesktopRuntimePaths>,
    pub(super) draft: DesktopRuntimePaths,
    choosing: bool,
    saving: bool,
    notice: Option<(String,bool)>,
}

#[derive(Clone, Copy)]
enum Worker
{
    Cad,
    OpenEms,
}

impl Editor
{
    pub(super) fn new() -> Self
    {
        let directory = settings_directory();
        let stored = directory.as_deref().ok_or_else(|| "사용자 상태 폴더를 확인하십시오.".to_owned())
            .and_then(|path| DesktopRuntimePaths::read_saved(path).map_err(|error| error.to_string()));
        let (saved,notice) = match stored
        {
            Ok(paths) => (Some(paths),None),
            Err(error) => (None,Some((error,true))),
        };
        let draft = saved.clone().unwrap_or_default();
        Self {directory,saved,draft,choosing:false,saving:false,notice}
    }

    pub(super) fn busy(&self) -> bool
    {
        self.choosing || self.saving
    }

    fn can_save(&self, checked_paths: Option<&DesktopRuntimePaths>, latest: Option<&DesktopRuntimeCheck>) -> bool
    {
        let Some(saved) = &self.saved else
        {
            return false;
        };
        self.draft != *saved && checked_paths == Some(&self.draft.resolve())
            && latest.is_some_and(|checked| valid_edits(&self.draft,saved,checked))
    }

    pub(super) fn render(&self, active: &DesktopRuntimePaths, checked_paths: Option<&DesktopRuntimePaths>,
        latest: Option<&DesktopRuntimeCheck>, checking: bool, cx: &mut Context<EnvironmentView>) -> Div
    {
        let editable = self.saved.is_some() && !self.busy() && !checking;
        let dirty = self.saved.as_ref().is_some_and(|saved| *saved != self.draft);
        let effective = self.draft.resolve();
        let checked = latest.filter(|_| checked_paths == Some(&effective));
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("경로와 연결"))
            .child(label("environment-path-priority","우선 순위 · 사용자 선택 · 환경 변수 · 설치 위치".to_owned()))
            .child(label("environment-path-config","환경 변수 · TRACEWAVE_CAD_WORKER · TRACEWAVE_OPENEMS".to_owned()))
            .children([
                (Worker::Cad,"cad","OCCT CAD 작업자",&active.cad,&self.draft.cad,&effective.cad,checked.map(|check| &check.cad)),
                (Worker::OpenEms,"openems","openEMS / CSXCAD",&active.openems,&self.draft.openems,&effective.openems,checked.map(|check| &check.openems)),
            ].into_iter().enumerate().map(|(index,(worker,id,title,current,selected,resolved,response))| {
                div().flex().flex_col().gap_1().child(section_title(title))
                    .child(label(format!("environment-path-{id}"),format!("적용 경로 · {}",path_label(current.as_deref()))))
                    .child(label(format!("environment-path-choice-{id}"),format!("사용자 선택 · {}",
                        selected.as_deref().map_or_else(|| "자동 검색".to_owned(),display_path))))
                    .when(current != resolved, |row| row.child(label(format!("environment-path-preview-{id}"),
                        format!("검사 후보 · {}", path_label(resolved.as_deref())))))
                    .when_some(response, |row,response| row.child(label(format!("environment-path-response-{id}"),
                        match response { Ok(result) => format!("응답 확인 · {result}"), Err(error) => format!("확인 필요 · {error}") })))
                    .when(editable, |row| row.child(div().flex().flex_wrap().gap_2()
                        .child(named_control(format!("environment-choose-{id}"),"실행 파일 선택",6 + index as isize * 2)
                            .aria_label(format!("{title} 실행 파일 선택"))
                            .on_click(cx.listener(move |view,_,window,cx| view.choose_worker(worker,window,cx))))
                        .when(selected.is_some(), |actions| actions.child(
                            named_control(format!("environment-default-{id}"),"자동 검색 사용",7 + index as isize * 2)
                                .aria_label(format!("{title} 자동 검색 사용"))
                                .on_click(cx.listener(move |view,_,_,cx| view.change_worker(worker,None,cx)))))))
            }))
            .when(dirty, |panel| panel.child(label("environment-path-dirty","미적용 경로 편집".to_owned())))
            .when_some(self.notice.as_ref(), |panel,(message,failed)| panel.child(
                div().id("environment-path-notice").accessibility_id("environment-path-notice")
                    .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone())))
            .when(editable && self.can_save(checked_paths,latest), |panel| {
                panel.child(control("environment-save-paths","경로 설정 저장",11)
                    .on_click(cx.listener(|view,_,_,cx| view.save_worker_paths(cx))))
            })
    }
}

fn path_label(path: Option<&Path>) -> String
{
    path.map_or_else(|| "경로 미구성".to_owned(),display_path)
}

/// @brief 바꾼 명시 실행 파일의 응답을 확인하고 자동 검색 설정의 복원을 허용한다.
fn valid_edits(draft: &DesktopRuntimePaths, saved: &DesktopRuntimePaths, check: &DesktopRuntimeCheck) -> bool
{
    (draft.cad == saved.cad || draft.cad.is_none() || check.cad.is_ok())
        && (draft.openems == saved.openems || draft.openems.is_none() || check.openems.is_ok())
}

impl EnvironmentView
{
    fn change_worker(&mut self, worker: Worker, path: Option<PathBuf>, cx: &mut Context<Self>)
    {
        match worker
        {
            Worker::Cad => self.runtime.draft.cad = path,
            Worker::OpenEms => self.runtime.draft.openems = path,
        }
        self.runtime.notice = None;
        cx.notify();
    }

    /// @brief 명시 실행 파일만 Windows 파일 선택으로 받아 미적용 후보에 둔다.
    fn choose_worker(&mut self, worker: Worker, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.runtime.busy() || self.checking
        {
            return;
        }
        self.runtime.choosing = true;
        let prompt = match worker
        {
            Worker::Cad => "OCCT 작업자 실행 파일 선택",
            Worker::OpenEms => "openEMS 실행 파일 선택",
        };
        let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,prompt:Some(prompt.into())});
        cx.spawn_in(window, async move |entity,cx| {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|_,cx| {
                let _ = entity.update(cx, |view,cx| {
                    view.runtime.choosing = false;
                    match chosen
                    {
                        Ok(Some(path)) => view.change_worker(worker,Some(path),cx),
                        Ok(None) => cx.notify(),
                        Err(error) =>
                        {
                            view.runtime.notice = Some((error,true));
                            cx.notify();
                        }
                    }
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 저장 직전에 작업자 응답을 재확인하고 사용자 파일을 쓴 뒤 새 작업에 적용한다.
    fn save_worker_paths(&mut self, cx: &mut Context<Self>)
    {
        if self.runtime.busy() || self.checking || !self.runtime.can_save(self.checked_paths.as_ref(),self.latest.as_ref())
        {
            return;
        }
        let (Some(directory),Some(expected)) = (self.runtime.directory.clone(),self.runtime.saved.clone()) else
        {
            return;
        };
        let draft = self.runtime.draft.clone();
        self.runtime.saving = true;
        self.runtime.notice = Some(("경로 저장 전 연결 재검사 중".to_owned(),false));
        cx.spawn(async move |entity,cx| {
            let (draft,effective,checked,outcome) = cx.background_executor().spawn(async move {
                let effective = draft.resolve();
                let checked = effective.check();
                let outcome = if valid_edits(&draft,&expected,&checked)
                {
                    draft.save(&directory,&expected).map_err(|error| error.to_string())
                }
                else
                {
                    Err("저장 전 작업자 재검사에서 응답을 확인하지 못했습니다.".to_owned())
                };
                (draft,effective,checked,outcome)
            }).await;
            let _ = entity.update(cx, |view,cx| {
                view.runtime.saving = false;
                view.checked_paths = Some(effective);
                view.latest = Some(checked);
                view.runtime.notice = Some(match outcome
                {
                    Ok(()) =>
                    {
                        draft.clone().apply_to_desktop();
                        view.paths = DesktopRuntimePaths::read();
                        view.runtime.saved = Some(draft);
                        cx.refresh_windows();
                        ("작업자 경로를 저장하고 적용했습니다.".to_owned(),false)
                    }
                    Err(error) => (error,true),
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
