//! @brief 저장된 설계 스윕의 후보, 고정 조건과 원래 계산 결과를 연결한다.

mod adoption;

use gpui::{Context, Div, FocusHandle, Role, Stateful, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;
use uuid::Uuid;

use super::{Scope, Tab, action, action_with_focus, array, source_button, status};
use crate::workspace::{Workspace, control, section_title};

const CANDIDATE_PAGE_SIZE: usize = 5;

pub(super) struct SweepView
{
    studies: Value,
    selected_study: Option<Uuid>,
    selected_row: Option<usize>,
    report: Value,
    page: Value,
    error: Option<String>,
    show_source: bool,
    tab_focus: FocusHandle,
    candidate_focus: Vec<FocusHandle>,
    previous_focus: FocusHandle,
    next_focus: FocusHandle,
    output_focus: FocusHandle,
    return_focus: FocusHandle,
    adoption_focus: FocusHandle,
    adoption: Option<adoption::Draft>,
    recovery_available: bool,
}

impl SweepView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {
            studies: Value::Null,
            selected_study: None,
            selected_row: None,
            report: Value::Null,
            page: Value::Null,
            error: None,
            show_source: false,
            tab_focus: cx.focus_handle().tab_index(13).tab_stop(true),
            candidate_focus: (0..CANDIDATE_PAGE_SIZE).map(|index| cx.focus_handle().tab_index(40+index as isize).tab_stop(true)).collect(),
            previous_focus: cx.focus_handle().tab_index(46).tab_stop(true),
            next_focus: cx.focus_handle().tab_index(47).tab_stop(true),
            output_focus: cx.focus_handle().tab_index(49).tab_stop(true),
            return_focus: cx.focus_handle().tab_index(40).tab_stop(true),
            adoption_focus: cx.focus_handle().tab_index(50).tab_stop(true),
            adoption: None,
            recovery_available: false,
        }
    }

    pub(super) fn tab_focus(&self) -> &FocusHandle
    {
        &self.tab_focus
    }

    pub(super) fn has_selection(&self) -> bool
    {
        self.selected_study.is_some()
    }

    pub(super) fn dialog(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        self.adoption.as_ref().map(|draft| draft.render(cx))
    }

    /// @brief 게시를 확인한 사본만 복구 목록에서 내리고 실제 진입 단추를 돌려준다.
    pub(super) fn clear_adoption(&mut self) -> FocusHandle
    {
        self.recovery_available = false;
        self.take_adoption_origin()
    }

    pub(super) fn has_adoption(&self) -> bool
    {
        self.adoption.is_some()
    }

    /// @brief 현재 프로젝트에 등록된 연구와 선택한 후보 페이지를 새로 읽는다.
    pub(super) fn list(&mut self, project: &Project)
    {
        self.error = None;
        self.recovery_available = false;
        match project.design_sweep_list()
        {
            Ok(studies) =>
            {
                self.studies = studies;
                if let Some(id) = self.selected_study
                {
                    self.read_report(project,id,self.offset());
                }
            }
            Err(error) =>
            {
                self.studies = Value::Null;
                self.report = Value::Null;
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
        match project.recover_sweep_selection()
        {
            Ok(recovery) => self.recovery_available = recovery.is_some(),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn select_study(&mut self, project: &Project, id: Uuid)
    {
        self.selected_study = Some(id);
        self.selected_row = None;
        self.show_source = false;
        self.read_report(project,id,0);
    }

    fn read_report(&mut self, project: &Project, id: Uuid, offset: usize)
    {
        self.report = Value::Null;
        self.page = Value::Null;
        self.error = None;
        match project.design_sweep_get(id,None)
        {
            Ok(report) =>
            {
                self.report = report;
                self.read_page(project,id,offset);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn read_page(&mut self, project: &Project, id: Uuid, offset: usize)
    {
        self.page = Value::Null;
        self.error = None;
        match project.design_sweep_page(id,offset,CANDIDATE_PAGE_SIZE)
        {
            Ok(page) =>
            {
                self.page = page;
                if self.selected_candidate().is_none()
                {
                    self.selected_row = None;
                }
            }
            Err(error) =>
            {
                self.selected_row = None;
                self.error = Some(error.to_string());
            }
        }
    }

    fn offset(&self) -> usize
    {
        self.page["offset"].as_u64().unwrap_or_default() as usize
    }

    fn selected_candidate(&self) -> Option<&Value>
    {
        let ordinal = self.selected_row? as u64;
        array(&self.page["candidates"]).iter().find(|row| row["ordinal"] == ordinal)
    }

    pub(super) fn render_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let studies = array(&self.studies["studies"]);
        let mut list = div().w(px(240.)).flex_none().flex().flex_col().gap_2()
            .child(section_title("연구 목록"))
            .when(self.recovery_available, |panel| panel.child(control("sweep-recover-adoption","이전 채택 접수 확인",24)
                .on_click(cx.listener(|workspace,_,window,cx| adoption::begin(workspace,None,window,cx)))))
            .when(studies.is_empty() && self.error.is_none(), |panel| {
                panel.child(status("sweep-empty","저장한 설계 스윕이 없습니다.".to_owned()))
            });
        for (index,row) in studies.iter().enumerate()
        {
            let Ok(id) = serde_json::from_value(row["study_id"].clone()) else
            {
                continue;
            };
            let title = row["name"].as_str().unwrap_or_default();
            let label = format!("{title} · {}", state_name(&row["state"]));
            list = list.child(source_button(format!("sweep-study-{index}"),label,index,self.selected_study == Some(id))
                .on_click(action(cx,move |view,project| view.sweep.select_study(project,id))));
        }
        list
    }

    pub(super) fn render_candidates(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            panel = panel.child(div().id("sweep-error").accessibility_id("sweep-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone()));
        }
        let Some(study) = self.selected_study.filter(|_| self.report.is_object()) else
        {
            return panel.when(self.error.is_none() && !array(&self.studies["studies"]).is_empty(), |panel| {
                panel.child(status("sweep-choose-study","연구 목록에서 저장한 연구를 선택하십시오.".to_owned()))
            });
        };
        panel.child(div().w_full().flex().flex_wrap().items_start().gap_4()
            .child(self.candidate_list(study,cx))
            .child(self.fixed_conditions(study,cx)))
    }

    fn candidate_list(&self, study: Uuid, cx: &mut Context<Workspace>) -> Div
    {
        let name = self.report["name"].as_str().unwrap_or_default();
        let counts = &self.report["counts"];
        let completion = format!("후보 {1}개 중 {0}개 완료",count(&counts["completed"]),count(&self.page["total"]));
        let progress = if self.report["state"] == "completed" {completion}
            else {format!("{} · {completion}",state_name(&self.report["state"]))};
        let mut panel = div().flex_1().min_w(px(340.)).flex().flex_col().gap_2()
            .child(status("sweep-study-name",format!("{name} · {}", study_kind(&self.report["type"]))))
            .child(status("sweep-progress",progress));
        for (index,row) in array(&self.page["candidates"]).iter().enumerate()
        {
            let Some(ordinal) = row["ordinal"].as_u64().map(|number| number as usize) else
            {
                continue;
            };
            let values = array(&row["values"]).iter().map(|item| value_text(item,&self.report["variable_labels"]))
                .collect::<Vec<_>>().join(" · ");
            let state = if row["validation_status"] == "valid" {state_name(&row["state"])}
                else {validation(&row["validation_status"])};
            let label = format!("후보 {} · {values} · {state}",ordinal+1);
            let row = source_button(format!("sweep-candidate-{ordinal}"),label,15+index,self.selected_row == Some(ordinal))
                .track_focus(&self.candidate_focus[index])
                .on_click(action(cx,move |view,_| view.sweep.selected_row = Some(ordinal)));
            panel = panel.child(row);
        }
        let offset = self.offset();
        let next = self.page["next_offset"].as_u64();
        panel = panel.child(div().w_full().flex().flex_wrap().gap_2()
            .when(offset > 0, |panel| panel.child(control("sweep-page-prev","이전 후보",46).track_focus(&self.previous_focus)
                .on_click(action_with_focus(cx,move |view,project| {
                    view.sweep.read_page(project,study,offset.saturating_sub(CANDIDATE_PAGE_SIZE));
                    (view.sweep.offset() == 0).then(|| view.sweep.next_focus.clone())
                }))))
            .when_some(next, |panel,next| panel.child(control("sweep-page-next","다음 후보",47).track_focus(&self.next_focus)
                .on_click(action_with_focus(cx,move |view,project| {
                    view.sweep.read_page(project,study,next as usize);
                    view.sweep.page["next_offset"].is_null().then(|| view.sweep.previous_focus.clone())
                })))));
        if let Some(row) = self.selected_candidate()
        {
            return panel.child(self.candidate_details(row,study,cx));
        }
        panel
    }

    fn candidate_details(&self, row: &Value, study: Uuid, cx: &mut Context<Workspace>) -> Div
    {
        let ordinal = row["ordinal"].as_u64().unwrap_or_default();
        let status_text = format!("후보 {} · 입력 {} · 접수 {}회",ordinal+1,validation(&row["validation_status"]),array(&row["attempts"]).len());
        let mut panel = div().w_full().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(status("sweep-candidate-detail",status_text))
            .when_some(row["cached_from_ordinal"].as_u64(), |panel, source| {
                panel.child(status("sweep-candidate-reuse",format!("최초 계산 후보 {}의 자료를 재사용했습니다.",source+1)))
            });
        for (index,finding) in array(&row["diagnostics"]).iter().enumerate()
        {
            if let Some(message) = finding["message_ko"].as_str()
            {
                panel = panel.child(status(format!("sweep-candidate-diagnostic-{index}"),message.to_owned()));
            }
        }
        if row["state"] == "completed" && row["results"]["dataset"].is_object()
        {
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .child(control("sweep-candidate-result","선택 후보 결과 보기",49).track_focus(&self.output_focus)
                    .on_click(action_with_focus(cx,move |view,project| {
                        view.tab = Tab::Network;
                        view.open_scope(project,Scope::Sweep {study});
                        view.select(project,json!({"kind":"sweep","study_id":study,"index":ordinal}));
                        view.detail.is_object().then(|| view.sweep.return_focus.clone())
                    })))
                .child(control("sweep-candidate-adoption","새 작업 사본으로 채택",50).track_focus(&self.adoption_focus)
                    .on_click(cx.listener(move |workspace,_,window,cx| adoption::begin(workspace,Some((study,ordinal)),window,cx)))));
        }
        panel
    }

    fn fixed_conditions(&self, study: Uuid, cx: &mut Context<Workspace>) -> Div
    {
        let snapshot = &self.report["snapshot"];
        let source = if self.report["source_revision_matches_current"] == true {"현재 개정과 일치"} else {"이전 연구 기준"};
        let spec = &self.report["specification"];
        let display = &self.report["budget_display"];
        let used = &self.report["usage_display"];
        let limit = &spec["budget"];
        let fields = [("sweep-budget-count","후보 상한",format!("{}개",count(&limit["max_candidates"]))),
            ("sweep-budget-solves","네이티브 계산",format!("{}회 · 상한 {}회",count(&self.report["budget_usage"]["native_solves"]),count(&limit["max_native_solves"]))),
            ("sweep-budget-time","누적 시간",format!("{} · 상한 {}",budget(&used["wall_seconds"]),budget(&display["wall_seconds"]))),
            ("sweep-budget-disk","디스크",format!("{} · 상한 {}",budget(&used["disk_bytes"]),budget(&display["disk_bytes"]))),
            ("sweep-budget-ram","RAM 상한",budget(&display["ram_bytes"]))];
        div().w(px(246.)).flex_none().flex().flex_col().gap_2()
            .child(section_title("고정 조건"))
            .child(status("sweep-study-revision-state",source.to_owned()))
            .children(fields.into_iter().map(|(id,label,value)| status(id,format!("{label} {value}"))))
            .child(status("sweep-study-validation","수치 수렴 · 독립 물리 검증 미확립".to_owned()))
            .child(control("sweep-source-details","고정 원문 식별자",50).aria_expanded(self.show_source)
                .on_click(action(cx,|view,_| view.sweep.show_source = !view.sweep.show_source)))
            .when(self.show_source, |panel| panel
                .child(status("sweep-study-revision",format!("기준 개정 {}",snapshot["revision_id"].as_str().unwrap_or("미기록"))))
                .child(status("sweep-study-snapshot",format!("스냅샷 {}",snapshot["snapshot_id"].as_str().unwrap_or("미기록"))))
                .child(status("sweep-study-id",format!("연구 ID {study}"))))
    }

    pub(super) fn return_to_candidates(&self, source: &Value, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        let study = self.selected_study?;
        if source["kind"] != "sweep" || source["study_id"] != json!(study)
        {
            return None;
        }
        Some(control("sweep-return-candidates","설계 스윕 후보로 돌아가기",40).track_focus(&self.return_focus)
            .on_click(action_with_focus(cx,|view,project| {
                view.tab = Tab::Sweep;
                view.sweep.list(project);
                let selected = view.sweep.selected_row.and_then(|ordinal| ordinal.checked_sub(view.sweep.offset()));
                Some(selected.and_then(|index| view.sweep.candidate_focus.get(index))
                    .unwrap_or_else(|| view.sweep.tab_focus()).clone())
            })))
    }
}

fn state_name(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("completed") => "완료",
        Some("ready") => "실행 준비",
        Some("planned") => "계획",
        Some("queued") => "대기",
        Some("running") => "실행 중",
        Some("resuming") => "재개 중",
        Some("cancel_requested") => "취소 요청",
        Some("interrupted") => "중단",
        Some("cancelled") => "취소",
        Some("failed") => "실패",
        Some("blocked") => "차단",
        Some("skipped") => "건너뜀",
        _ => "미기록",
    }
}

fn validation(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("valid") => "유효",
        Some("invalid") => "유효하지 않음",
        Some("unsupported") => "지원 범위 밖",
        _ => "미기록",
    }
}

fn study_kind(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("grid_sweep") => "설계 변수",
        Some("numerical_study") => "수치 설정",
        Some("circuit_sweep") => "외부 회로",
        _ => "종류 미기록",
    }
}

fn value_text(item: &Value, names: &Value) -> String
{
    let key = format!("{}:{}",item["kind"].as_str().unwrap_or_default(),item["id"].as_str().unwrap_or_default());
    let label = names[&key].as_str().or_else(|| item["name"].as_str()).unwrap_or("변수");
    let text = item["text"].as_str().unwrap_or("미기록");
    let unit = item["unit"].as_str().filter(|unit| *unit != "1").unwrap_or_default();
    format!("{label} {text} {unit}").trim_end().to_owned()
}

fn count(value: &Value) -> String
{
    value.as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string())
}

fn budget(value: &Value) -> String
{
    match (value["text"].as_str(),value["unit"].as_str())
    {
        (Some(text),Some(unit)) => format!("{text} {unit}"),
        _ => "미기록".to_owned(),
    }
}
