//! @brief 검토한 고정 부하와 외부 정합망의 실제 표본·전력 진단을 연결한다.

use gpui::{App, ClickEvent, Context, Div, FocusHandle, Role, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{ComparisonPoint, Error, PinnedResultQuery, Project, Result};
use uuid::Uuid;

use super::{Page, array, show, source_button, status, table_with_spans};
use crate::result_view::measurement::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use crate::result_view::network::{comparison_plot_named, impedance, sample_state, scalar};
use crate::result_view::{Tab, action, action_with_focus};
use crate::workspace::{Workspace, control, section_title};

const PAGE_SIZE: usize = 8;

#[derive(Default)]
pub(super) struct View
{
    load: Option<Source>,
    draft: Option<Draft>,
    stored: Option<Stored>,
}

struct Source
{
    details: Value,
    entry: Value,
    page: Value,
}

struct Draft
{
    load: Value,
    page: Value,
    circuit: Value,
    revision: Uuid,
    command: Uuid,
    name: Input,
    check: AnchoredControl,
    publish: AnchoredControl,
    review: Option<Review>,
}

struct Stored
{
    result: Source,
    load: Source,
    diagnostics: Value,
    basis: Value,
}

impl View
{
    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn entry_focus(&self, cx: &App) -> Option<FocusHandle>
    {
        self.draft.as_ref().map(|draft| draft.name.handle(cx))
    }

    pub(super) fn clear_result(&mut self)
    {
        self.stored = None;
    }

    pub(super) fn render_load(&self, library: &Value, circuit: Option<&Value>, page_focus: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let entries = array(&library["datasets"]);
        let mut panel = div().flex().flex_col().gap_2().child(section_title("고정 부하 선택"));
        if self.draft.is_some()
        {
            panel = panel.child(control("matching-resume-coupling","결합 검토 계속",46)
                .on_click(action(cx, |view, _| view.matching.page = Page::Result)));
        }
        else
        {
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .child(control("matching-import-load","복소 자료 가져오기",46).on_click(action(cx, |view, _| view.tab = Tab::Import)))
                .children(entries.iter().enumerate().map(|(index, entry)| {
                    let selected = self.load.as_ref().is_some_and(|load| load.entry["id"] == entry["id"]);
                    let entry = entry.clone();
                    source_button(format!("matching-load-{index}"),show(&entry["name"]).to_owned(),28 + index,selected)
                        .on_click(action(cx, move |view, project| {
                            view.matching.coupling.stored = None;
                            view.matching.coupling.load = None;
                            match Source::open(project,&entry)
                            {
                                Ok(source) =>
                                {
                                    view.matching.coupling.load = Some(source);
                                    view.matching.notice = None;
                                }
                                Err(error) => view.matching.notice = Some((error.to_string(),true)),
                            }
                        }))
                })));
        }
        let Some(load) = &self.load else
        {
            return panel.child(status("matching-load-empty","결합할 고정 복소 자료를 선택하십시오.".to_owned()));
        };
        panel.child(load.conditions())
            .when_some(circuit, |panel, circuit| {
                let expected = &circuit["definition"]["load_reference_plane"];
                let actual = &load.details["descriptor"]["reference_planes"][0];
                let plane_status = match (expected.as_str(), actual.as_str())
                {
                    (Some(expected), Some(actual)) if expected == actual => "일치",
                    (Some(_), Some(_)) => "불일치",
                    _ => "미정",
                };
                panel.child(status("matching-load-circuit",format!("회로 {} · 요구 부하 기준면 {} · 기준면 이름 {plane_status}",
                    show(&circuit["name"]),show(expected))))
                    .when(self.draft.is_none(), |panel| panel.child(
                        control("matching-begin-coupling","입력 확인과 결합 검토",91).on_click(cx.listener(begin)),
                    ))
            })
            .child(load.input_samples(page_focus, cx))
            .child(load.input_origin())
    }

    pub(super) fn render_result(&self, library: &Value, circuit: &Value, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            return draft.render(cx);
        }
        let outcomes = array(&library["datasets"]).iter().filter(|row| !circuit.is_null() && row["circuit_id"] == *circuit);
        let mut panel = div().flex().flex_col().gap_2().child(section_title("저장된 결합 결과"));
        panel = panel.child(div().flex().flex_wrap().gap_2().children(outcomes.enumerate().map(|(index,entry)| {
            let selected = self.stored.as_ref().is_some_and(|stored| stored.result.entry["id"] == entry["id"]);
            let entry = entry.clone();
            source_button(format!("matching-result-{index}"),show(&entry["name"]).to_owned(),28+index,selected)
                .on_click(action(cx, move |view,project| {
                    view.matching.open(project);
                    open_stored(&mut view.matching,project,&entry);
                }))
        })));
        if let Some(stored) = &self.stored
        {
            return panel.child(stored.render(cx));
        }
        panel.child(status("matching-result-empty","저장된 결합 결과를 고르거나 입력 데이터에서 새 결합을 검토하십시오.".to_owned()))
    }
}

impl Source
{
    fn open(project: &Project, entry: &Value) -> Result<Self>
    {
        let selection = json!({"kind":"network","dataset_id":entry["id"],"revision_id":project.head(),"snapshot_id":null});
        let details = project.describe_result(&selection)?;
        let page = samples(project,&details,0,PAGE_SIZE)?;
        Ok(Self {details,entry:entry.clone(),page})
    }

    fn conditions(&self) -> Div
    {
        let descriptor = &self.details["descriptor"];
        let ports = array(&descriptor["port_ids"]).len();
        let count = number(&descriptor["sample_count"]);
        let start = hz(&descriptor["frequency_min_hz"]);
        let stop = hz(&descriptor["frequency_max_hz"]);
        let interval = format!("{} · {ports}포트 · {count}개 · {start}–{stop}",show(&descriptor["parameter_kind"]));
        let reference = impedance(&descriptor["z0_ohm"][0]);
        let basis = if descriptor["z0_frequency_dependent"] == true { "첫 주파수 Z0" } else { "Z0" };
        let plane = show(&descriptor["reference_planes"][0]);
        let port = show(&descriptor["port_names"][0]);
        div().flex().flex_col().gap_1()
            .child(status("matching-load-name",show(&self.entry["name"]).to_owned()))
            .child(status("matching-load-axis",interval))
            .child(status("matching-load-basis",format!("포트 {port} · {basis} {reference} · 기준면 {plane}")))
            .child(status("matching-load-wave",format!("파 정의 {} · 시간 규약 {} · 모드 {} · 전류 방향 {}",
                show(&descriptor["wave_definition"]),show(&descriptor["phasor_convention"]),show(&descriptor["port_modes"][0]),
                show(&descriptor["current_orientation"][0]))))
            .child(status("matching-load-digest",format!("고정 복소 자료 SHA-256 {}",show(&self.details["pin"]["dataset_sha256"]))))
            .child(status("matching-load-frequency-policy","기록된 주파수의 순서와 Hz 단위 사용 · 보간 및 외삽 없음".to_owned()))
    }

    /// @brief 고정한 부하의 원래 복소 표본을 제한된 페이지로 읽는다.
    fn input_samples(&self, focus: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let offset = number(&self.page["offset"]);
        let total = number(&self.page["total"]);
        let end = offset + array(&self.page["samples"]).len();
        let last = total.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;
        let next = self.page["next_offset"].as_u64();
        let caption = if end == offset + 1 { format!("입력 표본 {end} / {total}개") }
            else { format!("입력 표본 {}–{end} / {total}개", offset + 1) };
        div().flex().flex_col().gap_2()
            .child(single_table(&self.page, &self.details["descriptor"]["parameter_kind"]))
            .child(status("matching-load-page", caption.clone()).role(Role::Group).aria_label(caption).track_focus(focus))
            .child(div().flex().flex_wrap().gap_2()
                .when(offset > PAGE_SIZE, |bar| bar.child(input_page_button("matching-load-first", "첫 입력 표본", 86, 0, true, cx)))
                .when(offset > 0, |bar| bar.child(input_page_button("matching-load-prev", "이전 입력 표본", 87,
                    offset.saturating_sub(PAGE_SIZE), offset <= PAGE_SIZE, cx)))
                .when_some(next, |bar, next| bar.child(input_page_button("matching-load-next", "다음 입력 표본", 88,
                    next as usize, next as usize == last, cx)))
                .when(end.saturating_add(PAGE_SIZE) < total, |bar| {
                    bar.child(input_page_button("matching-load-last", "마지막 입력 표본", 89, last, true, cx))
                }))
    }

    /// @brief 선택한 데이터의 등록 ID와 보존 원본의 참조를 읽기 전용으로 표시한다.
    fn input_origin(&self) -> Div
    {
        let raw = &self.entry["raw"];
        div().flex().flex_col().gap_1().child(section_title("입력 원본"))
            .child(status("matching-load-id",format!("등록 ID {}",show(&self.entry["id"]))))
            .child(status("matching-load-created",format!("등록 기준 개정 {}",show(&self.entry["created_revision"]))))
            .when(!raw.is_null(), |panel| panel
                .child(status("matching-load-raw-uri",format!("보존 경로 {}",show(&raw["uri"]))))
                .child(status("matching-load-raw-sha",format!("입력 원본 SHA-256 {}",show(&raw["sha256"])))))
            .children(array(&self.entry["inputs"]).iter().enumerate().map(|(index, source)| {
                status(format!("matching-load-parent-{index}"),format!("상위 자료 ID {}",show(source)))
            }))
    }
}

/// @brief 선택한 부하의 고정 식별자로 페이지를 조회하고 성공한 페이지를 갱신한다.
fn input_page_button(id: &'static str, title: &'static str, tab: isize, offset: usize, boundary: bool,
    cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    control(id,title,tab).on_click(action_with_focus(cx, move |view, project| {
        let load = view.matching.coupling.load.as_mut()?;
        match samples(project,&load.details,offset,PAGE_SIZE)
        {
            Ok(page) =>
            {
                load.page = page;
                view.matching.notice = None;
                boundary.then(|| view.matching.load_page_focus.clone())
            }
            Err(error) =>
            {
                view.matching.notice = Some((error.to_string(),true));
                None
            }
        }
    }))
}

impl Draft
{
    fn input(&self, cx: &App) -> Result<Value>
    {
        Ok(json!({"expected_revision":self.revision,"operation":"circuit_apply",
            "parameters":{"name":self.name.value(cx)?,"dataset_id":self.load["source"]["dataset_id"],"circuit_id":self.circuit["id"]}}))
    }

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let verified = self.review.as_ref().filter(|review| review.candidate["can_apply"] == true);
        div().flex().flex_col().gap_2().child(section_title("고정 부하 결합 검토"))
            .child(status("matching-coupling-selection",format!("부하 {} · 회로 {}",show(&self.load["label"]),show(&self.circuit["name"]))))
            .child(self.name.render())
            .child(div().flex().flex_wrap().gap_2()
                .child(control("matching-check-coupling","결합 후보 계산",81).track_focus(&self.check.focus)
                    .anchor_scroll(Some(self.check.anchor.clone())).on_click(cx.listener(review)))
                .when(verified.is_some(), |bar| bar.child(control("matching-apply-coupling","검토한 결합 적용",82)
                    .track_focus(&self.publish.focus).anchor_scroll(Some(self.publish.anchor.clone())).on_click(cx.listener(publish))))
                .child(control("matching-cancel-coupling","결합 검토 취소",83).on_click(action_with_focus(cx, |view, _| {
                    view.matching.coupling.draft = None;
                    view.matching.notice = None;
                    view.matching.page = Page::Load;
                    Some(view.matching.load_focus.clone())
                }))))
            .when_some(verified, |panel, review| {
                let candidate = &review.candidate;
                let basis = &candidate["matching_conditions"];
                let load_page = if candidate["load_page"].is_null() { &self.page } else { &candidate["load_page"] };
                panel.child(conditions(basis, &candidate["descriptor"])).child(curves(load_page,&candidate["page"]))
                    .child(result_table(load_page,&candidate["page"],&candidate["diagnostics"],"부하 S11"))
            })
    }
}

impl Stored
{
    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let count = number(&self.result.page["total"]);
        let offset = number(&self.result.page["offset"]);
        let next = self.result.page["next_offset"].as_u64();
        let s_parameters = self.load.details["descriptor"]["parameter_kind"] == "S";
        let page = if s_parameters {"부하 S11"} else {"원래 부하 Z (Ω)"};
        let detail = format!("파생 자료 {} · 원본 부하 {}",show(&self.result.entry["name"]),show(&self.load.entry["name"]));
        let source = &self.result.details;
        let assessments = array(&source["historical_assessments"]);
        div().flex().flex_col().gap_2()
            .child(status("matching-result-source",detail))
            .child(status("matching-result-digest",format!("파생 복소 자료 SHA-256 {}",show(&source["pin"]["dataset_sha256"]))))
            .child(status("matching-result-created",format!("결합 입력 개정 {}", show(&self.result.entry["created_revision"]))))
            .child(status("matching-result-load-digest",format!("원래 부하 SHA-256 {}", show(&self.load.details["pin"]["dataset_sha256"]))))
            .child(conditions(&self.basis, &source["descriptor"]))
            .when(assessments.is_empty(), |panel| {
                panel.child(status("matching-result-assessment-empty", "저장 목표 평가 미정".to_owned()))
            })
            .children(assessments.iter().enumerate().map(|(index, entry)| {
                status(format!("matching-result-assessment-{index}"), format!("평가 {} · 목표 개정 {}",
                    show(&entry["name"]), show(&entry["target_revision_id"])))
            }))
            .when(s_parameters, |panel| panel.child(curves(&self.load.page,&self.result.page)))
            .child(result_table(&self.load.page,&self.result.page,&self.diagnostics["diagnostics"],page))
            .child(status("matching-result-page",format!("{}–{} / {count}개",offset + 1, offset + array(&self.result.page["samples"]).len())))
            .child(div().flex().gap_2()
                .when(offset > 0, |bar| bar.child(control("matching-result-prev","이전 결합 표본",84)
                    .on_click(action(cx, move |view, project| page_at(&mut view.matching,project,offset.saturating_sub(PAGE_SIZE))))))
                .when_some(next, |bar, next| bar.child(control("matching-result-next","다음 결합 표본",85)
                    .on_click(action(cx, move |view, project| page_at(&mut view.matching,project,next as usize))))))
    }
}

fn begin(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, project| {
        let matching = &mut view.matching;
        let load = matching.coupling.load.as_ref()?;
        let circuit = matching.selected()?.clone();
        let entry = Input::new("matching-coupling-name","새 결합 결과 이름",String::new(),80,&scroll,window,cx);
        let handle = entry.handle(cx);
        reveal_focus(handle.clone(),entry.anchor.clone(),window,cx);
        let draft = Draft {load:load.details.clone(),page:load.page.clone(),circuit,revision:project.head(),command:Uuid::new_v4(),
            name:entry,check:AnchoredControl::new(81,&scroll,window,cx),publish:AnchoredControl::new(82,&scroll,window,cx),review:None};
        matching.coupling.draft = Some(draft);
        matching.notice = None;
        matching.page = Page::Result;
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn review(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, project| {
        let matching = &mut view.matching;
        let draft = matching.coupling.draft.as_mut()?;
        draft.review = None;
        matching.notice = None;
        let outcome = draft.input(cx).and_then(|input| {
            let current = project.describe_result(&draft.load["source"])?;
            if current["pin"] != draft.load["pin"]
            {
                return Err(Error::Integrity("검토할 부하의 고정 원본이 바뀌었습니다."));
            }
            let candidate = project.preview_network_edit(&input)?;
            if candidate["can_apply"] != true
            {
                matching.notice = Some((format!("{} {}",show(&candidate["issues"][0]["code"]),
                    show(&candidate["issues"][0]["message"])),true));
                return Ok(None);
            }
            if candidate["load_page"].is_null()
            {
                draft.page = samples(project,&draft.load,0,201)?;
            }
            draft.review = Some(Review {input, candidate});
            Ok(Some(draft.publish.focus.clone()))
        });
        match outcome
        {
            Ok(Some(handle)) =>
            {
                reveal_focus(handle.clone(),draft.publish.anchor.clone(),window,cx);
                Some(handle)
            }
            Ok(None) => None,
            Err(error) =>
            {
                matching.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn publish(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        let matching = &mut view.matching;
        let draft = matching.coupling.draft.as_mut()?;
        let original = draft.review.take()?;
        let result = draft.input(cx).and_then(|input| {
            if input != original.input
            {
                return Err(Error::Conflict("검토 후 결합 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let digest = original.candidate["review_hash"].as_str().ok_or(Error::Conflict("적용할 결합 검토 해시가 없습니다."))?;
            project.apply_circuit_application_review(&input,digest,draft.command)
        });
        match result
        {
            Ok(source) =>
            {
                matching.coupling.draft = None;
                matching.open(project);
                let entry = array(&matching.library["datasets"]).iter().find(|entry| entry["id"] == source["dataset_id"]).cloned();
                if let Some(entry) = entry
                {
                    open_stored(matching,project,&entry);
                }
                if matching.notice.is_none()
                {
                    matching.notice = Some(("검토한 결합을 파생 복소 자료로 적용했습니다.".to_owned(),false));
                }
                Some(matching.result_focus.clone())
            }
            Err(error) =>
            {
                matching.notice = Some((error.to_string(),true));
                let handle = draft.check.focus.clone();
                reveal_focus(handle.clone(),draft.check.anchor.clone(),window,cx);
                Some(handle)
            }
        }
    }).flatten();
    if workspace.update_results(|view,_| !view.matching.coupling.has_draft()) == Some(true)
    {
        workspace.scroll.set_offset(Default::default());
    }
    focus(next,window,cx);
}

fn open_stored(matching: &mut super::MatchingView, project: &Project, entry: &Value)
{
    matching.coupling.stored = None;
    matching.notice = None;
    let value = (|| {
        let result = Source::open(project,entry)?;
        let original = array(&matching.library["datasets"]).iter().find(|source| source["id"] == entry["inputs"][0])
            .ok_or(Error::Integrity("결합 결과의 원래 부하 참조가 없습니다."))?;
        let load = Source::open(project,original)?;
        let mut basis = project.desktop_matching_conditions(&result.details["source"], &result.details["pin"])?;
        if !basis["source_hash"].is_null() && basis["source_hash"] != load.details["pin"]["dataset_sha256"]
        {
            return Err(Error::Integrity("저장 결합 조건의 부하 해시가 입력 복소 자료와 다릅니다."));
        }
        if basis.is_null()
        {
            basis = json!({"load_reference_plane":load.details["descriptor"]["reference_planes"][0],
                "input_reference_plane":result.details["descriptor"]["reference_planes"][0]});
        }
        let rows = diagnostics(project,&result,0)?;
        Ok::<_, Error>(Stored {result, load, diagnostics:rows, basis})
    })();
    match value
    {
        Ok(stored) => matching.coupling.stored = Some(stored),
        Err(error) => matching.notice = Some((error.to_string(),true)),
    }
}

fn page_at(matching: &mut super::MatchingView, project: &Project, offset: usize)
{
    let Some(stored) = matching.coupling.stored.as_mut() else
    {
        return;
    };
    let value = (|| {
        let load = samples(project,&stored.load.details,offset,PAGE_SIZE)?;
        let result = samples(project,&stored.result.details,offset,PAGE_SIZE)?;
        Ok::<_, Error>((load,result,diagnostics(project,&stored.result,offset)?))
    })();
    match value
    {
        Ok((load,result,diagnostics)) =>
        {
            stored.load.page = load;
            stored.result.page = result;
            stored.diagnostics = diagnostics;
            matching.notice = None;
        }
        Err(error) => matching.notice = Some((error.to_string(),true)),
    }
}

fn samples(project: &Project, details: &Value, offset: usize, limit: usize) -> Result<Value>
{
    let mut response = project.read_pinned_result(&details["source"],&details["pin"],PinnedResultQuery::Page {
        channel:[0,0],offset,limit,
    })?;
    Ok(response["page"].take())
}

fn diagnostics(project: &Project, result: &Source, offset: usize) -> Result<Value>
{
    project.read_pinned_network_diagnostics(&result.details["source"],&result.details["pin"],&result.entry["dataset"],
        &json!({"offset":offset,"limit":PAGE_SIZE}))
}

/// @brief 미리보기와 저장 결과의 기준면, Z0와 기록된 모델 범위를 공통 형식으로 표시한다.
fn conditions(basis: &Value, descriptor: &Value) -> Div
{
    let z0 = impedance(&descriptor["z0_ohm"][0]);
    let reference = if descriptor["z0_frequency_dependent"] == true { "첫 표본 Z0" } else { "Z0" };
    div().flex().flex_col().gap_1().child(section_title("결합 계산 조건"))
        .child(status("matching-basis-planes",format!("부하 기준면 {} · 회로 입력 기준면 {}",
            show(&basis["load_reference_plane"]),show(&basis["input_reference_plane"]))))
        .child(status("matching-basis-impedance",format!("{reference} · {z0}")))
        .when(basis["power_basis"] == "unit_incident_power_at_each_input", |panel| {
            panel.child(status("matching-basis-power", "표본마다 단위 입사 전력 기준".to_owned()))
        })
        .when(basis["loss_model"] == "ideal_rlc_only", |panel| {
            panel.child(status("matching-basis-model", "이상 RLC · 부품 기생성분 미입력 · 방사 효율 미평가".to_owned()))
        })
}

fn curves(load: &Value, result: &Value) -> Div
{
    let points = array(&load["samples"]).iter().zip(array(&result["samples"])).filter_map(|(before,after)| {
        let frequency = before["frequency_hz"].as_f64()?;
        (before["frequency_hz"] == after["frequency_hz"]).then(|| ComparisonPoint {frequency_hz:frequency,
            magnitude:[before["magnitude_db"].as_f64(),after["magnitude_db"].as_f64()]})
    }).collect::<Vec<_>>();
    comparison_plot_named(&points,"dB",["부하 S11","결합 S11"])
}

fn single_table(page: &Value, kind: &Value) -> gpui::Stateful<Div>
{
    let unit = match kind.as_str()
    {
        Some("Z") => "복소 Z (Ω)",
        Some("Y") => "복소 Y (S)",
        _ => "복소 S11",
    };
    let rows = array(&page["samples"]).iter().enumerate().map(|(i,row)| {
        (format!("matching-load-sample-{i}"),vec![hz(&row["frequency_hz"]),ri(row),impedance(&row["z0_ohm"][0]),sample_state(&row["status"]).to_owned()])
    }).collect();
    table_with_spans("matching-load-samples","고정 부하의 기록 복소 표본",&["주파수",unit,"표본 Z0","상태"],&[2,5,2,2],rows)
}

fn result_table(load: &Value, result: &Value, diagnostic: &Value, original: &'static str) -> gpui::Stateful<Div>
{
    let diagnostics = array(diagnostic);
    let rows = array(&load["samples"]).iter().zip(array(&result["samples"])).take(PAGE_SIZE).enumerate().map(|(i,(before,after))| {
        let diagnostic = diagnostics.get(i).and_then(|row| (row["frequency_hz"] == after["frequency_hz"]).then_some(row));
        let budget = diagnostic.map_or(&Value::Null, |row| &row["power_budget"]);
        (format!("matching-coupled-sample-{i}"),vec![hz(&after["frequency_hz"]),ri(before),ri(after),
            sample_state(&after["status"]).to_owned(),percent(&budget["after_load_fraction"]),percent(&budget["after_reflected_fraction"]),
            percent(&budget["ideal_circuit_loss_fraction"])])
    }).collect();
    table_with_spans("matching-coupled-samples","원래 복소값과 결합 복소값·단위 입사 전력",
        &["주파수",original,"결합 S11","상태","부하 수용","반사","회로 소산"],&[2,5,5,2,3,3,3],rows)
}

fn number(value: &Value) -> usize
{
    value.as_u64().and_then(|value| usize::try_from(value).ok()).unwrap_or(0)
}

fn hz(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(), |frequency| {
        if frequency >= 1e9 { format!("{} GHz", frequency/1e9) } else { format!("{frequency} Hz") }
    })
}

fn ri(row: &Value) -> String
{
    match (row["real"].as_f64(),row["imag"].as_f64())
    {
        (Some(real),Some(imaginary)) => format!("{} {:+.6e}j",scalar(real),imaginary),
        _ => "미기록".to_owned(),
    }
}

fn percent(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미평가".to_owned(), |ratio| format!("{:.6}%",100.0*ratio))
}
