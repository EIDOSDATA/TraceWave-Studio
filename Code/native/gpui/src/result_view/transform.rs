//! @brief 고정 복소 자료의 원래 기준과 별도 변환 후보를 검토한다.

mod plane;
mod fixtures;
mod time_gate;

use gpui::{App, ClickEvent, Context, Div, FocusHandle, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{ComparisonPoint, Error, PinnedResultQuery, Project, Result};
use uuid::Uuid;

use super::{ResultView, Scope, Tab, action, array, status, table, table_with_spans};
use super::measurement::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use super::network::{complex_text, impedance, sample_state, transform_plot};
use crate::workspace::{Workspace, control, section_title};

const PAGE_SIZE: usize = 201;
const DIAGNOSTICS_SIZE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation
{
    Convert(&'static str),
    Renormalize,
    ShiftPlane,
    DeembedFixtures,
    TimeGate,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page
{
    Conditions,
    Candidate,
    Diagnostics,
}

pub(super) struct TransformView
{
    draft: Option<Draft>,
    entry: Value,
    diagnostics: Option<Value>,
    notice: Option<(String, bool)>,
    begin_focus: FocusHandle,
    saved_focus: FocusHandle,
}

struct Draft
{
    source: Value,
    revision: Uuid,
    command: Uuid,
    page: Page,
    operation: Option<Operation>,
    name: Input,
    reference: Input,
    plane: plane::Plane,
    fixtures: fixtures::Fixtures,
    time_gate: time_gate::TimeGate,
    check: AnchoredControl,
    apply: AnchoredControl,
    candidate_tab: AnchoredControl,
    reviewed: Option<Verified>,
    channel: usize,
    original: Value,
}

struct Verified
{
    review: Review,
    pages: Vec<Value>,
}

impl TransformView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {draft:None,entry:Value::Null,diagnostics:None,notice:None,
            begin_focus:cx.focus_handle().tab_index(54).tab_stop(true),
            saved_focus:cx.focus_handle().tab_index(55).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn reset_selection(&mut self)
    {
        self.entry = Value::Null;
        self.diagnostics = None;
        self.notice = None;
    }

    pub(super) fn set_source(&mut self, project: &Project, detail: &Value)
    {
        if detail["source"]["kind"] == "network"
        {
            match project.pinned_network_record(&detail["source"],&detail["pin"])
            {
                Ok(entry) => self.entry = entry,
                Err(error) => self.notice = Some((error.to_string(),true)),
            }
        }
    }

    pub(super) fn actions(&self, detail: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let source = &detail["source"];
        div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_2()
                .when(!self.entry.is_null() && source["revision_id"] == detail["current_revision_id"] && source["snapshot_id"].is_null(),
                    |row| row.child(control("network-transform-open","복소 자료 변환",54).track_focus(&self.begin_focus)
                        .on_click(cx.listener(begin))))
                .when(!self.entry["diagnostics"].is_null(), |row| row.child(
                    control("network-transform-stored-diagnostics","계산 진단",55).track_focus(&self.saved_focus)
                        .on_click(action(cx, |view,project| {
                            if view.transform.diagnostics.is_some()
                            {
                                view.transform.diagnostics = None;
                            }
                            else
                            {
                                view.transform.read_diagnostics(project,&view.detail,0);
                            }
                        })))))
            .when_some(self.diagnostics.as_ref(), |panel, page| panel.child(saved_diagnostics(page,cx)))
            .when_some(self.notice.as_ref(), |panel, notice| panel.child(message(notice)))
    }

    pub(super) fn dialog(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        self.draft.as_ref().map(|draft| draft.render(self.notice.as_ref(),cx))
    }

    fn read_diagnostics(&mut self, project: &Project, detail: &Value, offset: usize)
    {
        let value = project.read_pinned_network_diagnostics(&detail["source"],&detail["pin"],&self.entry["dataset"],
            &json!({"offset":offset,"limit":DIAGNOSTICS_SIZE}));
        match value
        {
            Ok(page) =>
            {
                self.diagnostics = Some(page);
                self.notice = None;
            }
            Err(error) => self.notice = Some((error.to_string(),true)),
        }
    }
}

impl Draft
{
    fn input(&self, cx: &App) -> Result<Value>
    {
        let options = match self.operation
        {
            Some(Operation::Convert(kind)) => json!({"operation":"convert","parameter_kind":kind}),
            Some(Operation::Renormalize) => json!({"operation":"renormalize",
                "reference":{"text":self.reference.value(cx)?,"unit":"ohm","source_refs":[]}}),
            Some(Operation::ShiftPlane) => self.plane.options(cx)?,
            Some(Operation::DeembedFixtures) => self.fixtures.options()?,
            Some(Operation::TimeGate) => self.time_gate.options(cx)?,
            None => return Err(Error::Schema("복소 변환 종류를 선택하십시오.")),
        };
        Ok(json!({"expected_revision":self.revision,"operation":"transform",
            "parameters":{"name":self.name.value(cx)?,"dataset_id":self.source["source"]["dataset_id"],"options":options}}))
    }

    fn render(&self, notice: Option<&(String,bool)>, cx: &mut Context<Workspace>) -> Div
    {
        let navigation = [("network-transform-conditions","변환 조건",Page::Conditions),
            ("network-transform-candidate","변환 후보",Page::Candidate),
            ("network-transform-diagnostic-tab","조건과 진단",Page::Diagnostics)];
        let accepted = self.reviewed.as_ref().is_some_and(|result| result.review.candidate["can_apply"] == true);
        div().flex().flex_col().gap_2().w_full()
            .child(div().id("network-transform-dialog").accessibility_id("network-transform-dialog").role(Role::Dialog)
                .aria_label("복소 자료 변환").flex().flex_col().gap_3().p_3()
                .border_1().border_color(rgb(0x8298aa)).rounded(px(4.))
                .child(section_title("복소 자료 변환"))
                .child(status("network-transform-pinned", format!("{} · 원본 SHA-256 {}",
                    text(&self.source["label"]),text(&self.source["pin"]["dataset_sha256"]))))
                .child(div().flex().flex_wrap().gap_2().children(navigation.into_iter().enumerate().map(|(index,(id,title,page))| {
                    control(id,title,50 + index as isize).aria_selected(page == self.page)
                        .when(page == Page::Candidate, |button| button.track_focus(&self.candidate_tab.focus)
                            .anchor_scroll(Some(self.candidate_tab.anchor.clone())))
                        .when(page == self.page, |button| button.bg(rgb(0xe5eefc)))
                        .on_click(action(cx, move |view,_| {
                            if let Some(draft) = &mut view.transform.draft
                            {
                                draft.page = page;
                            }
                        }))
                })))
                .when_some(notice, |panel, notice| panel.child(message(notice)))
                .child(div().id("network-transform-actions-anchor").flex().flex_wrap().gap_2()
                    .anchor_scroll(Some(self.check.anchor.clone()))
                    .child(control("network-transform-review","변환 후보 검토",86).track_focus(&self.check.focus)
                        .on_click(cx.listener(preview)))
                    .when(accepted, |row| row.child(div().id("network-transform-apply-anchor")
                        .anchor_scroll(Some(self.apply.anchor.clone()))
                        .child(control("network-transform-apply","파생 자료 적용",87).track_focus(&self.apply.focus)
                            .on_click(cx.listener(publish)))))
                    .child(control("network-transform-cancel","변환 닫기",88).on_click(cx.listener(close))))
                .child(match self.page
                {
                    Page::Conditions => self.conditions(cx),
                    Page::Candidate => self.candidate(cx),
                    Page::Diagnostics => self.diagnostics(),
                }))
    }

    fn conditions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let operations = [("network-transform-to-s","S",Operation::Convert("S")),
            ("network-transform-to-z","Z",Operation::Convert("Z")),("network-transform-to-y","Y",Operation::Convert("Y")),
            ("network-transform-renormalize","Z0 재정규화",Operation::Renormalize),
            ("network-transform-shift-plane","기준면 이동",Operation::ShiftPlane),
            ("network-transform-deembed-fixtures","양쪽 치구 제거",Operation::DeembedFixtures),
            ("network-transform-time-gate","시간 게이트",Operation::TimeGate)];
        let scattering = self.source["descriptor"]["parameter_kind"] == "S";
        let two_ports = array(&self.source["descriptor"]["port_ids"]).len() == 2;
        div().flex().flex_col().gap_2().child(self.name.render())
            .child(div().flex().flex_wrap().gap_2().children(operations.into_iter().enumerate()
                .filter(|(_,(_,_,operation))| match operation
                {
                    Operation::Convert(_) => true,
                    Operation::Renormalize | Operation::ShiftPlane | Operation::TimeGate => scattering,
                    Operation::DeembedFixtures => scattering && two_ports,
                })
                .map(|(index,(id,name,operation))| {
                    let active = self.operation == Some(operation);
                    control(id,name,58 + index as isize).aria_selected(active).when(active, |button| button.bg(rgb(0xe5eefc)))
                        .on_click(action(cx, move |view,project| {
                            if let Some(draft) = &mut view.transform.draft
                            {
                                if draft.operation != Some(operation)
                                {
                                    draft.operation = Some(operation);
                                    draft.reviewed = None;
                                    view.transform.notice = None;
                                    if operation == Operation::DeembedFixtures
                                    {
                                        if let Err(error) = draft.fixtures.load(project,draft.revision,&draft.source["source"]["dataset_id"])
                                        {
                                            view.transform.notice = Some((error.to_string(),true));
                                        }
                                    }
                                }
                            }
                        }))
                })))
            .when(self.operation == Some(Operation::Renormalize), |panel| panel.child(self.reference.render()))
            .when(self.operation == Some(Operation::ShiftPlane), |panel| panel.child(self.plane.render(cx)))
            .when(self.operation == Some(Operation::DeembedFixtures), |panel| panel.child(self.fixtures.render(cx)))
            .when(self.operation == Some(Operation::TimeGate), |panel| panel.child(self.time_gate.render()))
            .child(basis(&self.source["descriptor"],&Value::Null))
    }

    fn candidate(&self, cx: &mut Context<Workspace>) -> Div
    {
        let Some(prepared) = self.reviewed.as_ref().filter(|draft| draft.review.candidate["can_apply"] == true) else
        {
            return div().child(status("network-transform-unreviewed","변환 조건에서 후보를 검토하십시오.".to_owned()));
        };
        let index = self.channel;
        let transformed = &prepared.pages[index];
        let channel = &transformed["channel"];
        let count = prepared.pages.len();
        let shown = array(&transformed["samples"]).len();
        let total = transformed["total"].as_u64().unwrap_or_default();
        div().flex().flex_col().gap_2()
            .child(status("network-transform-preview-page",format!("행렬 채널 {}행 {}열 · 표본 {total}개 중 {shown}개 표시",
                channel["row"].as_u64().unwrap_or_default() + 1,channel["column"].as_u64().unwrap_or_default() + 1)))
            .when(count > 1, |panel| panel.child(div().flex().gap_2()
                .child(control("network-transform-prev-channel","이전 검토 채널",63)
                    .on_click(action(cx, move |view,project| change_channel(view,project,(index + count - 1) % count))))
                .child(control("network-transform-next-channel","다음 검토 채널",64)
                    .on_click(action(cx, move |view,project| change_channel(view,project,(index + 1) % count))))))
            .child(curves(&self.original,transformed))
            .child(samples_table(&self.original,transformed))
    }

    fn diagnostics(&self) -> Div
    {
        let Some(verified) = self.reviewed.as_ref().map(|verified| &verified.review.candidate) else
        {
            return div().child(basis(&self.source["descriptor"],&Value::Null));
        };
        let diagnostics = array(&verified["diagnostics"]);
        div().flex().flex_col().gap_2().child(basis(&self.source["descriptor"],&verified["descriptor"]))
            .when(verified["can_apply"] == true, |panel| panel
                .child(status("network-transform-preview-diagnostic-count",format!("앞 {}개 진단 · 전체 {}개 · 저장 후 계산 진단에서 조회",
                    diagnostics.len(),verified["diagnostic_count"])))
                .children(time_gate::details("network-transform-preview",diagnostics.first()))
                .child(diagnostic_table("network-transform-preview-diagnostics",diagnostics,0))
                .children(modal_table("network-transform-preview-modal-table",diagnostics,0)))
    }
}

fn begin(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project| {
        let source = &view.detail["source"];
        if source["kind"] != "network" || source["revision_id"] != json!(project.head()) || !source["snapshot_id"].is_null()
        {
            view.transform.notice = Some(("현재 개정의 고정 네트워크 자료를 선택하십시오.".to_owned(),true));
            return None;
        }
        view.transform.notice = None;
        let default_name = format!("{} 변환",text(&view.detail["label"]).chars().take(250).collect::<String>());
        let name = Input::new("network-transform-name","파생 자료 이름",default_name,56,&scroll,window,cx);
        let next = name.handle(cx);
        let plane = plane::Plane::new(&view.detail,&scroll,window,cx);
        let time_gate = time_gate::TimeGate::new(&scroll,window,cx);
        view.transform.draft = Some(Draft {source:view.detail.clone(),revision:project.head(),command:Uuid::new_v4(),
            page:Page::Conditions,operation:None,name,
            reference:Input::new("network-transform-z0","새 기준 임피던스 Ω",String::new(),68,&scroll,window,cx),plane,
            fixtures:fixtures::Fixtures::default(),time_gate,
            check:AnchoredControl::new(86,&scroll,window,cx),apply:AnchoredControl::new(87,&scroll,window,cx),
            candidate_tab:AnchoredControl::new(51,&scroll,window,cx),
            reviewed:None,channel:0,original:Value::Null});
        Some(next)
    }).flatten();
    if next.is_some()
    {
        workspace.scroll.set_offset(Default::default());
    }
    focus(next,window,cx);
}

fn close(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,_| {
        view.transform.draft = None;
        view.transform.notice = None;
        view.transform.begin_focus.clone()
    });
    workspace.scroll.set_offset(Default::default());
    focus(next,window,cx);
}

fn preview(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project| {
        let transform = &mut view.transform;
        let draft = transform.draft.as_mut()?;
        draft.reviewed = None;
        let pending = (|| {
            let input = draft.input(cx)?;
            let (candidate,pages) = project.preview_network_transform_review(&input)?;
            if let Some(first) = pages.first()
            {
                draft.original = pinned_page(project,&draft.source,first)?;
            }
            Ok::<_,Error>(Verified {review:Review {input,candidate},pages})
        })();
        match pending
        {
            Ok(verified) if verified.review.candidate["can_apply"] == true =>
            {
                draft.reviewed = Some(verified);
                draft.channel = 0;
                draft.page = Page::Candidate;
                transform.notice = None;
                let next = draft.candidate_tab.focus.clone();
                reveal_focus(next.clone(),draft.candidate_tab.anchor.clone(),window,cx);
                Some(next)
            }
            Ok(verified) =>
            {
                let issue = &verified.review.candidate["issues"][0];
                transform.notice = Some((format!("{} {}",text(&issue["code"]),text(&issue["message"])),true));
                draft.page = Page::Conditions;
                Some(draft.check.focus.clone())
            }
            Err(error) =>
            {
                transform.notice = Some((error.to_string(),true));
                draft.page = Page::Conditions;
                Some(draft.check.focus.clone())
            }
        }
    }).flatten();
    workspace.scroll.set_offset(Default::default());
    focus(next,window,cx);
}

fn publish(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view,project| {
        let draft = view.transform.draft.as_mut()?;
        let applied = (|| {
            let input = draft.input(cx)?;
            let review = draft.reviewed.as_ref().ok_or(Error::Conflict("변환 후보를 검토하십시오."))?;
            if review.review.input != input
            {
                return Err(Error::Conflict("검토 후 변환 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = review.review.candidate["review_hash"].as_str().ok_or(Error::Conflict("복소 변환의 검토 해시가 없습니다."))?;
            project.apply_network_transform_review(&input,hash,draft.command)
        })();
        match applied
        {
            Ok(selection) =>
            {
                view.transform.draft = None;
                view.tab = Tab::Network;
                view.open_scope(project,Scope::Current);
                view.select(project,selection);
                view.transform.notice = Some(("변환 결과를 별도 개정의 파생 자료로 적용했습니다.".to_owned(),false));
                Some(view.transform.saved_focus.clone())
            }
            Err(error) =>
            {
                draft.page = Page::Conditions;
                view.transform.notice = Some((error.to_string(),true));
                Some(draft.check.focus.clone())
            }
        }
    }).flatten();
    workspace.scroll.set_offset(Default::default());
    focus(next,window,cx);
}

fn change_channel(view: &mut ResultView, project: &Project, index: usize)
{
    let Some(draft) = &mut view.transform.draft else
    {
        return;
    };
    let Some(page) = draft.reviewed.as_ref().and_then(|verified| verified.pages.get(index)) else
    {
        return;
    };
    match pinned_page(project,&draft.source,page)
    {
        Ok(original) =>
        {
            draft.original = original;
            draft.channel = index;
            view.transform.notice = None;
        }
        Err(error) => view.transform.notice = Some((error.to_string(),true)),
    }
}

fn pinned_page(project: &Project, source: &Value, candidate: &Value) -> Result<Value>
{
    let [row,column] = ["row","column"].map(|axis| candidate["channel"][axis].as_u64().map(|index| index as usize));
    let (Some(row), Some(column)) = (row,column) else
    {
        return Err(Error::Integrity("복소 후보의 행렬 채널 참조가 없습니다."));
    };
    let mut original = project.read_pinned_result(&source["source"],&source["pin"],
        PinnedResultQuery::Page {channel:[row,column],offset:0,limit:PAGE_SIZE})?;
    Ok(original["page"].take())
}

fn saved_diagnostics(page: &Value, cx: &mut Context<Workspace>) -> Div
{
    let offset = page["offset"].as_u64().unwrap_or_default() as usize;
    let rows = array(&page["diagnostics"]);
    let next = page["next_offset"].as_u64().map(|index| index as usize);
    div().flex().flex_col().gap_2()
        .child(status("network-transform-diagnostics-span",format!("계산 진단 {}~{}번 · 총 {}건 · SHA-256 {}",
            offset + usize::from(!rows.is_empty()),offset + rows.len(),page["total"],text(&page["artifact"]["sha256"]))))
        .children(time_gate::details("network-transform-saved",rows.first()))
        .child(div().flex().gap_2()
            .when(offset > 0, |bar| bar.child(control("network-transform-diagnostics-prev","이전 진단",56)
                .on_click(action(cx, move |view,project| {
                    view.transform.read_diagnostics(project,&view.detail,offset.saturating_sub(DIAGNOSTICS_SIZE));
                }))))
            .when_some(next, |bar, next| bar.child(control("network-transform-diagnostics-next","다음 진단",57)
                .on_click(action(cx, move |view,project| view.transform.read_diagnostics(project,&view.detail,next))))))
        .child(diagnostic_table("network-transform-saved-diagnostic-table",rows,offset))
        .children(modal_table("network-transform-saved-modal-table",rows,offset))
}

fn basis(source: &Value, candidate: &Value) -> Div
{
    let show_candidate = !candidate.is_null();
    let rows = array(&source["port_ids"]).iter().enumerate().map(|(index,_)| {
        let mut row = vec![text(&source["port_names"][index]).to_owned(),text(&source["reference_planes"][index]).to_owned()];
        if show_candidate
        {
            row.push(text(&candidate["reference_planes"][index]).to_owned());
        }
        row.push(impedance(&source["z0_ohm"][index]));
        if show_candidate
        {
            row.push(impedance(&candidate["z0_ohm"][index]));
        }
        (format!("network-transform-port-{index}"), row)
    }).collect();
    let kind = text(&source["parameter_kind"]);
    let convention = format!("원본 {kind} · 파 정의 {} · 시간 규약 {}",text(&source["wave_definition"]),text(&source["phasor_convention"]));
    let dependence = |value: &Value| {
        if value["z0_ohm"].is_null()
        {
            "미정"
        }
        else if value["z0_frequency_dependent"] == true
        {
            "주파수별"
        }
        else
        {
            "고정"
        }
    };
    let mut columns = vec!["포트","원래 기준면"];
    if show_candidate
    {
        columns.push("후보 기준면");
    }
    columns.push("원래 첫 Z0");
    if show_candidate
    {
        columns.push("후보 첫 Z0");
    }
    div().flex().flex_col().gap_1()
        .child(status("network-transform-basis",convention))
        .child(status("network-transform-reference-axis",if show_candidate
        {
            format!("원래 Z0 {} · 후보 Z0 {}",dependence(source),dependence(candidate))
        }
        else
        {
            format!("원래 Z0 {}",dependence(source))
        }))
        .child(table("network-transform-reference-table","복소 변환 포트와 기준면",&columns,rows))
}

fn curves(original: &Value, candidate: &Value) -> Div
{
    let before = array(&original["samples"]);
    let after = array(&candidate["samples"]);
    let magnitude = |sample: &Value| {
        let [real,imag] = ["real","imag"].map(|field| sample[field].as_f64());
        real.zip(imag).map(|(real,imag)| real.hypot(imag)).filter(|value| value.is_finite())
    };
    let points = before.iter().zip(after).filter_map(|(left,right)| {
        Some(ComparisonPoint {frequency_hz:left["frequency_hz"].as_f64()?,magnitude:[magnitude(left),magnitude(right)]})
    }).collect::<Vec<_>>();
    transform_plot(&points,[unit(original),unit(candidate)])
}

fn samples_table(original: &Value, candidate: &Value) -> Stateful<Div>
{
    let [original_unit,candidate_unit] = [unit(original),unit(candidate)];
    let rows = array(&original["samples"]).iter().zip(array(&candidate["samples"])).enumerate().map(|(index,(left,right))| {
        (format!("network-transform-sample-{index}"),vec![frequency(&left["frequency_hz"]),
            format!("{} {original_unit}",complex_text(&left["real"],&left["imag"])),
            format!("{} {candidate_unit}",complex_text(&right["real"],&right["imag"])),
            sample_state(&left["status"]).to_owned(),sample_state(&right["status"]).to_owned()])
    }).collect();
    table_with_spans("network-transform-sample-table","원본과 변환 후보의 실제 복소 표본",
        &["주파수","원본 실수부·허수부","후보 실수부·허수부","원본 상태","후보 상태"],&[1,2,2,1,1],rows)
}

fn diagnostic_table(id: &'static str, samples: &[Value], offset: usize) -> Stateful<Div>
{
    if samples.first().and_then(time_gate::method).is_some()
    {
        let rows = samples.iter().enumerate().map(|(index,row)| {
            (format!("{id}-{}",offset+index),vec![frequency(&row["frequency_hz"]),sample_state(&row["status"]).to_owned()])
        }).collect();
        return table(id,"시간 게이트의 원래 주파수 표본",&["주파수","상태"],rows);
    }
    if samples.first().is_some_and(|sample| sample["operation"] == "shift_plane")
    {
        let rows = samples.iter().enumerate().map(|(index,row)| {
            (format!("{id}-{}",offset+index),vec![frequency(&row["frequency_hz"]),sample_state(&row["status"]).to_owned(),
                row["valid_channels"].to_string()])
        }).collect();
        return table(id,"정합 선로 이동 진단",&["주파수","상태","유효 채널"],rows);
    }
    if samples.first().is_some_and(|row| row.get("fixture_condition_numbers").is_some() || row.get("missing_inputs").is_some())
    {
        let rows = samples.iter().enumerate().map(|(index,row)| {
            (format!("{id}-{}",offset+index),vec![frequency(&row["frequency_hz"]),sample_state(&row["status"]).to_owned(),
                number(&row["fixture_condition_numbers"][0]),number(&row["fixture_condition_numbers"][1]),
                number(&row["relative_residual"]),fixture_reason(row)])
        }).collect();
        return table_with_spans(id,"치구 제거 수치 진단",&["주파수","상태","왼쪽 조건수","오른쪽 조건수","결합 잔차","근거"],
            &[1,1,1,1,1,2],rows);
    }
    let rows = samples.iter().enumerate().map(|(index,row)| {
        (format!("{id}-{}",offset+index),vec![frequency(&row["frequency_hz"]),sample_state(&row["status"]).to_owned(),
            number(&row["condition_number"]),number(&row["relative_residual"]),
            number(&row["first_conversion"]["condition_number"]),number(&row["first_conversion"]["relative_residual"])])
    }).collect();
    table(id,"복소 변환 수치 진단",&["주파수","상태","조건수","상대 잔차","S→Z 조건수","S→Z 잔차"],rows)
}

fn fixture_reason(row: &Value) -> String
{
    if let Some(inputs) = row["missing_inputs"].as_array()
    {
        let missing = inputs.iter().map(|name| match name.as_str()
        {
            Some("left") => "왼쪽",
            Some("combined") => "결합",
            Some("right") => "오른쪽",
            _ => "미정",
        }).collect::<Vec<_>>().join(", ");
        return format!("{missing} 표본 누락");
    }
    match row["reason"].as_str()
    {
        Some("forward_transmission") => "정방향 전송",
        Some("fixture_transfer") => "치구 전송 행렬",
        Some("derived_transfer") => "파생 전송 행렬",
        Some("derived_scattering") => "파생 산란 행렬",
        Some("cascade_residual") => "원래 결합 재구성",
        _ => "—",
    }.to_owned()
}

fn modal_table(id: &'static str, samples: &[Value], offset: usize) -> Option<Stateful<Div>>
{
    let rows = samples.iter().enumerate().flat_map(|(index,sample)| {
        array(&sample["modal_samples"]).iter().enumerate().map(move |(port,row)| {
            (format!("{id}-{}-{port}",offset+index),vec![frequency(&row["frequency_hz"]),text(&row["mode"]).to_owned(),
                number(&row["alpha_np_per_m"]),number(&row["beta_rad_per_m"]),number(&row["mode_impedance_ohm"])])
        })
    }).collect::<Vec<_>>();
    (!rows.is_empty()).then(|| table(id,"정합 분산표의 직접 표본",&["주파수","모드","감쇠 (Np·m⁻¹)","위상 상수 (rad·m⁻¹)","Z0 (Ω)"],rows))
}

fn number(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "—".to_owned(), |value| format!("{value:.6e}"))
}

fn frequency(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "—".to_owned(), |hz| format!("{:.9} GHz",hz / 1e9))
}

fn unit(page: &Value) -> &str
{
    match page["unit"].as_str()
    {
        Some("ohm") => "Ω",
        Some("S") => "S",
        _ => "1",
    }
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("—")
}

fn message((detail, bad): &(String,bool)) -> Stateful<Div>
{
    div().id("network-transform-message").accessibility_id("network-transform-message")
        .role(if *bad {Role::Alert} else {Role::Status}).aria_label(detail.clone()).child(detail.clone())
}
