//! @brief 실제 작업자 검사의 시각과 범위를 보존하고 선택 기록을 내보낸다.

use std::collections::VecDeque;
use std::path::Path;

use gpui::{Context, Div, Role, div, prelude::*, rgb};
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

use super::EnvironmentView;
use crate::recent_projects::display_path;
use crate::workspace::{control, label, named_control, section_title};

const RECENT: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum Scope
{
    Active,
    Candidate,
    Save,
}

impl Scope
{
    fn caption(self) -> &'static str
    {
        match self
        {
            Self::Active => "적용 경로 검사",
            Self::Candidate => "후보 경로 검사",
            Self::Save => "저장 전 재검사",
        }
    }

    fn code(self) -> &'static str
    {
        match self
        {
            Self::Active => "active",
            Self::Candidate => "candidate",
            Self::Save => "candidate_save_check",
        }
    }
}

#[derive(Clone)]
pub(super) struct Record
{
    pub(super) paths: DesktopRuntimePaths,
    pub(super) check: DesktopRuntimeCheck,
    scope: Scope,
}

#[derive(Default)]
pub(super) struct View
{
    records: VecDeque<Record>,
    selected: usize,
    worker: usize,
    pub(super) saving: bool,
    notice: Option<(String,bool)>,
}

impl View
{
    pub(super) fn latest(&self) -> Option<&Record>
    {
        self.records.front()
    }

    /// @brief 실패를 포함한 실제 응답을 선택한 실행 경로와 함께 최근 목록에 저장한다.
    pub(super) fn add(&mut self, paths: DesktopRuntimePaths, check: DesktopRuntimeCheck, scope: Scope)
    {
        self.records.push_front(Record {paths,check,scope});
        self.records.truncate(RECENT);
        self.selected = 0;
        self.worker = 0;
        self.notice = None;
    }

    pub(super) fn render(&self, cx: &mut Context<EnvironmentView>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2().child(section_title("이 창의 연결 검사 기록"));
        let Some(record) = self.records.get(self.selected) else
        {
            return panel.child(label("environment-no-check","연결 검사를 실행하십시오.".to_owned()));
        };
        panel = panel.children(self.records.iter().enumerate().map(|(index, record)| {
            let state = if record.check.cad.is_ok() && record.check.openems.is_ok() { "응답 확인" } else { "확인 필요" };
            let title = format!("{} · {} · {state}",record.check.checked_at,record.scope.caption());
            let selected = self.selected == index;
            named_control(format!("environment-diagnostic-{index}"), title, 12 + index as isize)
                .aria_selected(selected).when(selected, |row| row.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view,_,_,cx| {
                    view.diagnosis.selected = index;
                    view.diagnosis.worker = 0;
                    view.diagnosis.notice = None;
                    cx.notify();
                }))
        }));
        let rows = [
            ("cad","OCCT CAD 작업자",&record.paths.cad,&record.check.cad),
            ("openems","openEMS / CSXCAD",&record.paths.openems,&record.check.openems),
        ];
        let (key,title,path,response) = rows[self.worker];
        let message = match response
        {
            Ok(response) => format!("응답과 버전 · {response}"),
            Err(error) => format!("원인 · {error}"),
        };
        panel.child(div().flex().flex_wrap().gap_2().children(rows.into_iter().enumerate().map(|(index,(id,title,_,check))| {
            let state = if check.is_ok() { "응답 확인" } else { "확인 필요" };
            named_control(format!("environment-diagnostic-worker-{id}"),format!("{title} · {state}"),20 + index as isize)
                .role(Role::RadioButton).aria_selected(index == self.worker)
                .when(index == self.worker, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view,_,_,cx| {
                    view.diagnosis.worker = index;
                    cx.notify();
                }))
        })))
            .child(div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(section_title(format!("{title} 검사 상세")))
                .child(label("environment-checked-at",format!("검사 시각 · {}",record.check.checked_at)))
                .child(label("environment-check-scope",record.scope.caption().to_owned()))
                .child(label("environment-diagnostic-path",path.as_deref().map_or_else(|| "경로 미구성".to_owned(),display_path)))
                .child(label("environment-diagnostic-response",message))
                .when(response.is_err(), |detail| {
                    let next = if key == "cad"
                    {
                        "경로와 연결에서 CAD 실행 파일과 OCCT 라이브러리를 확인하십시오."
                    }
                    else
                    {
                        "경로와 연결에서 openEMS 실행 파일과 같은 배포본의 CSXCAD를 확인하십시오."
                    };
                    detail.child(label("environment-diagnostic-next",next.to_owned()))
                }))
            .child(label("environment-diagnostic-physics","검사 범위 · 경로 및 작업자 응답 · 물리 정확도 미평가".to_owned()))
            .when_some(self.notice.as_ref(), |panel,(message,failed)| panel.child(
                div().id("environment-diagnostic-notice").accessibility_id("environment-diagnostic-notice")
                    .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone())))
            .when(!self.saving, |panel| panel.child(control("environment-diagnostic-save","선택한 기록 저장",22)
                .on_click(cx.listener(|view,_,_,cx| view.save_diagnostic(cx)))))
    }
}

impl EnvironmentView
{
    /// @brief 사용자가 확인한 검사 기록을 선택한 새 파일에 저장한다.
    fn save_diagnostic(&mut self, cx: &mut Context<Self>)
    {
        if self.diagnosis.saving || self.runtime.busy() || self.checking
        {
            return;
        }
        let Some(record) = self.diagnosis.records.get(self.diagnosis.selected).cloned() else
        {
            return;
        };
        self.diagnosis.saving = true;
        self.diagnosis.notice = Some(("진단 기록의 저장 위치를 선택하십시오.".to_owned(),false));
        let chooser = cx.prompt_for_new_path(Path::new(""), Some("tracewave-runtime-diagnostics.json"));
        cx.spawn(async move |entity,cx| {
            let notice = match chooser.await
            {
                Ok(Ok(Some(path))) => cx.background_executor().spawn(async move {
                    match record.check.save_report(&path,&record.paths,record.scope.code(),env!("CARGO_PKG_VERSION"))
                    {
                        Ok(()) => (format!("진단 기록을 저장했습니다. {}",display_path(&path)),false),
                        Err(error) => (error.to_string(),true),
                    }
                }).await,
                Ok(Err(error)) => (error.to_string(),true),
                _ => ("진단 기록 저장을 취소했습니다.".to_owned(),false),
            };
            let _ = entity.update(cx, |view,cx| {
                view.diagnosis.saving = false;
                view.diagnosis.notice = Some(notice);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
