//! @brief 선택한 결과의 고정 목표 평가, 당시 기준과 실제 표본을 표시한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{Project, TargetAssessmentQuery};
use uuid::Uuid;

use super::network::{impedance, scalar};
use super::{action, action_with_focus, array, source_button, status, table_with_spans};
use crate::workspace::{Workspace, control, scroll_focus, scroll_focus_if, section_title};

const PAGE_SIZE: usize = 201;

mod review;

pub(super) struct TargetAssessmentView
{
    selected: Option<Uuid>,
    summary: Value,
    page: Value,
    criterion: usize,
    previous: FocusHandle,
    next: FocusHandle,
    launch: FocusHandle,
    original: Option<Value>,
    original_button: FocusHandle,
    original_body: FocusHandle,
    original_anchor: ScrollAnchor,
    _original_scroll: [Subscription; 2],
    draft: Option<review::Draft>,
    notice: Option<String>,
    error: Option<String>,
}

impl TargetAssessmentView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let original_button = cx.focus_handle().tab_index(67).tab_stop(true);
        let original_body = cx.focus_handle().tab_index(68).tab_stop(true);
        let original_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus_if(&original_button, &original_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus(&original_body, &original_anchor, window, cx),
        ];
        Self {selected:None,summary:Value::Null,page:Value::Null,criterion:0,draft:None,notice:None,error:None,
            previous:cx.focus_handle().tab_index(84).tab_stop(true),next:cx.focus_handle().tab_index(85).tab_stop(true),
            launch:cx.focus_handle().tab_index(71).tab_stop(true),original:None,original_button,original_body,
            original_anchor,_original_scroll:subscriptions}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn reset(&mut self)
    {
        self.selected = None;
        self.summary = Value::Null;
        self.page = Value::Null;
        self.criterion = 0;
        self.notice = None;
        self.error = None;
        self.original = None;
    }

    fn open(&mut self, project: &Project, source: &Value, id: Uuid)
    {
        self.reset();
        self.selected = Some(id);
        match project.read_pinned_target_assessment(&source["source"],&source["pin"],id,TargetAssessmentQuery::Summary)
        {
            Ok(summary) => self.summary = summary,
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn samples(&mut self, project: &Project, source: &Value, offset: usize)
    {
        let Some(id) = self.selected else
        {
            return;
        };
        let query = TargetAssessmentQuery::Points {criterion:self.criterion,offset,limit:PAGE_SIZE};
        match project.read_pinned_target_assessment(&source["source"],&source["pin"],id,query)
        {
            Ok(page) =>
            {
                self.page = page;
                self.error = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn list(&self, source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        if self.draft.is_some()
        {
            return div();
        }
        let entries = array(&source["historical_assessments"]);
        let mut panel = div().w_full().flex().flex_col().gap_2().child(section_title("저장된 평가"));
        if entries.is_empty()
        {
            let label = if source.is_object() {"선택한 결과에 저장된 평가가 없습니다."} else {"결과 원본을 먼저 선택하십시오."};
            return panel.child(status("target-assessment-empty",label.to_owned()));
        }
        panel = panel.children(entries.iter().enumerate().filter_map(|(index,entry)| {
            let id = Uuid::parse_str(entry["id"].as_str()?).ok()?;
            Some(source_button(format!("target-assessment-{index}"),text(&entry["name"]).to_owned(),12 + index,self.selected == Some(id))
                .on_click(action(cx,move |view,project| view.target_assessment.open(project,&view.detail,id))))
        }));
        panel
    }

    pub(super) fn render(&self, source: &Value, identity: Div, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            panel = panel.child(div().id("target-assessment-error").accessibility_id("target-assessment-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        if let Some(draft) = &self.draft
        {
            return panel.child(draft.render(cx));
        }
        if source["source"]["kind"] == "network"
        {
            panel = panel.child(review::buttons(&self.launch,self.summary.is_object(),cx));
        }
        else if source["source"]["kind"] == "solver"
        {
            panel = panel.child(review::solver_button(&self.launch,cx));
        }
        if let Some(message) = &self.notice
        {
            panel = panel.child(status("target-assessment-notice",message.clone()));
        }
        if self.summary.is_null()
        {
            return panel.when(source.is_object(), |panel| panel.child(identity));
        }
        let report = &self.summary["assessment"];
        let criteria = array(&report["criteria"]);
        let name = text(&self.summary["entry"]["name"]);
        panel.child(status("target-assessment-summary",format!("{name} · {}",decision(&report["status"]))))
            .when_some(frequency_band(report), |panel, span| panel.child(status("target-assessment-band-range", span)))
            .child(div().id("target-original-area").anchor_scroll(Some(self.original_anchor.clone())).flex().flex_col().gap_2()
                .child(div().flex().child(self.original_controls(cx)))
                .when_some(self.original.as_ref(), |panel, original| panel.child(self.original_panel(original, cx))))
            .child(div().flex().flex_wrap().gap_3()
                .child(div().min_w(px(380.)).flex_1().flex().flex_col().gap_2()
                    .child(self.criteria(criteria,cx)).child(self.sample_table(report,cx)))
                .child(provenance(&self.summary,source)))
    }

    fn read_original(&mut self, project: &Project, source: &Value, id: Uuid, offset: usize)
    {
        match project.read_desktop_target_original(&source["source"], &source["pin"], id, offset)
        {
            Ok(page) =>
            {
                self.original = Some(page);
                self.error = None;
            }
            Err(error) =>
            {
                self.error = Some(error.to_string());
            }
        }
    }

    fn original_controls(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let label = if self.original.is_some()
        {
            "목표 원문 닫기"
        }
        else
        {
            "목표 원문 보기"
        };
        control("target-assessment-original-open", label, 67).track_focus(&self.original_button)
            .aria_selected(self.original.is_some())
            .on_click(cx.listener(|workspace, _, window, cx| {
                let next = workspace.update_results(|view, project| {
                    let assessment = &mut view.target_assessment;
                    if assessment.original.take().is_some()
                    {
                        return Some(assessment.original_button.clone());
                    }
                    let id = assessment.selected?;
                    assessment.read_original(project, &view.detail, id, 0);
                    assessment.original.as_ref().map(|_| assessment.original_body.clone())
                }).flatten();
                if let Some(focus) = next
                {
                    window.on_next_frame(move |window, cx| {
                        focus.focus(window, cx);
                        window.refresh();
                    });
                }
                cx.notify();
            }))
    }

    fn original_panel(&self, original: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let navigation = [("target-original-prev", "이전 원문", "previous_offset"),
            ("target-original-next", "다음 원문", "next_offset")];
        let controls = navigation.into_iter().enumerate().filter_map(|(index, (id, title, key))| {
            let offset = original[key].as_u64()? as usize;
            Some(control(id, title, 69 + index as isize).on_click(action_with_focus(cx, move |view, project| {
                let assessment = &mut view.target_assessment;
                let id = assessment.selected?;
                assessment.read_original(project, &view.detail, id, offset);
                Some(assessment.original_body.clone())
            })))
        });
        div().id("target-original-body").accessibility_id("target-original-body").role(Role::Group)
            .aria_label("봉인한 목표의 원문").track_focus(&self.original_body)
            .flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("봉인한 당시 목표"))
            .child(status("target-original-revision", format!("목표 개정 {}", text(&original["target_revision_id"]))))
            .child(status("target-original-hash", format!("원문 SHA-256 {}", text(&original["sha256"]))))
            .child(status("target-original-page", format!("JSON 표시 {}–{} / {}자",
                number(&original["offset"]) + 1, number(&original["end"]), number(&original["total"]))))
            .child(div().flex().gap_2().children(controls))
            .child(status("target-original-content", text(&original["text"]).to_owned()).font_family("Consolas"))
    }

    fn criteria(&self, criteria: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(criterion_table("저장된 목표별 판정",criteria))
            .child(div().flex().flex_wrap().gap_2().children(criteria.iter().enumerate().map(|(index,row)| {
                source_button(format!("target-assessment-select-criterion-{index}"),metric(&row["metric"]).to_owned(),50 + index,
                    self.criterion == index).on_click(action(cx,move |view,_| {
                    let assessment = &mut view.target_assessment;
                    assessment.criterion = index;
                    assessment.page = Value::Null;
                    assessment.error = None;
                }))
            })))
    }

    fn sample_table(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let criterion = &report["criteria"][self.criterion];
        let preview = self.page.is_null();
        let (points, offset, total) = if preview
        {
            (array(&criterion["points_preview"]),0,number(&criterion["point_count"]))
        }
        else
        {
            (array(&self.page["points"]),number(&self.page["offset"]),number(&self.page["total"]))
        };
        let (scale, unit) = frequency_unit(&report["frequency_max_hz"]);
        let rows = points.iter().enumerate().map(|(index,point)| {
            (format!("target-assessment-point-{}",offset + index),sample_cells(point,scale,unit,&criterion["limit"]["unit"]))
        }).collect();
        let label = if preview {"저장된 미리보기"} else {"저장된 표본"};
        let start = if points.is_empty() {0} else {offset + 1};
        div().flex().flex_col().gap_2()
            .when_some(estimated_span(criterion,scale,unit),|panel,message|
                panel.child(status("target-assessment-sampled-span",message)))
            .child(status("target-assessment-sample-range",format!("{label} {start}–{} / {total}건",offset + points.len())))
            .child(div().flex().flex_wrap().gap_2()
                .when(preview && total > 0,|bar| bar.child(control("target-assessment-all","전체 표본 보기",83)
                    .on_click(action_with_focus(cx,|view,project| {
                        let assessment = &mut view.target_assessment;
                        assessment.samples(project,&view.detail,0);
                        assessment.page["next_offset"].is_number().then(|| assessment.next.clone())
                    }))))
                .when(offset > 0,|bar| bar.child(control("target-assessment-prev","이전 목표 표본",84).track_focus(&self.previous)
                    .on_click(action_with_focus(cx,move |view,project| {
                        let assessment = &mut view.target_assessment;
                        assessment.samples(project,&view.detail,offset.saturating_sub(PAGE_SIZE));
                        (assessment.page["offset"] == 0).then(|| assessment.next.clone())
                    }))))
                .when_some(self.page["next_offset"].as_u64(),|bar,next| bar.child(control("target-assessment-next","다음 목표 표본",85)
                    .track_focus(&self.next).on_click(action_with_focus(cx,move |view,project| {
                        let assessment = &mut view.target_assessment;
                        assessment.samples(project,&view.detail,next as usize);
                        (assessment.page["next_offset"].is_null() && assessment.page["offset"].as_u64().is_some_and(|offset| offset > 0))
                            .then(|| assessment.previous.clone())
                    })))))
            .child(table_with_spans("target-assessment-samples","실제 목표 표본",
                &["주파수","값","판정","이유"],&[2,2,2,4],rows))
    }
}

fn criterion_table(title: &'static str, criteria: &[Value]) -> gpui::Stateful<Div>
{
    let rows = criteria.iter().enumerate().map(|(index,row)| {
        let coverage = &row["coverage"];
        let counts = format!("{} / {}",number(&coverage["available"]),number(&coverage["required"]));
        let sign = if row["operator"] == "le" {"≤"} else {"≥"};
        let limit = &row["limit"];
        (format!("target-assessment-criterion-{index}"),vec![metric(&row["metric"]).to_owned(),
            format!("{sign} {}",quantity(&limit["value"],&limit["unit"])),counts,
            decision(&row["status"]).to_owned(),text(&row["reason"]).to_owned()])
    }).collect();
    table_with_spans("target-assessment-criteria",title,&["지표","한계","가능 / 요구","판정","이유"],&[2,2,2,2,4],rows)
}

fn sample_cells(point: &Value, scale: f64, unit: &str, metric_unit: &Value) -> Vec<String>
{
    let hz = point["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(),|hz| format!("{} {unit}",scalar(hz / scale)));
    let value = if point["value_state"] == "negative_infinity" {"−∞ dB".to_owned()} else {quantity(&point["value"],metric_unit)};
    let reason = point["reason"].as_str().unwrap_or("—").to_owned();
    vec![hz,value,decision(&point["status"]).to_owned(),reason]
}

fn frequency_band(report: &Value) -> Option<String>
{
    let low = report["frequency_min_hz"].as_f64()?;
    let high = report["frequency_max_hz"].as_f64()?;
    let (scale, unit) = frequency_unit(&report["frequency_max_hz"]);
    Some(format!("평가 표본 범위 {}–{} {unit}", scalar(low / scale), scalar(high / scale)))
}

fn estimated_span(criterion: &Value, scale: f64, unit: &str) -> Option<String>
{
    let estimate = &criterion["sampled_estimate"];
    let low = estimate["low_hz"].as_f64()?;
    let high = estimate["high_hz"].as_f64()?;
    Some(format!("표본에서 추정한 분수 대역폭 {} · {}–{} {unit}",
        quantity(&estimate["value"],&estimate["unit"]),scalar(low / scale),scalar(high / scale)))
}

fn provenance(summary: &Value, source: &Value) -> Div
{
    let assessment = &summary["assessment"];
    let evidence = &assessment["evidence"];
    let target = evidence.get("target_original").unwrap_or(&evidence["target_original_summary"]);
    let descriptor = &source["descriptor"];
    let context = &assessment["context"];
    let port = array(&descriptor["port_ids"]).iter().position(|id| id == &context["port_id"]);
    let port_name = port.map_or_else(|| "미정".to_owned(),|index| {
        let name = descriptor["port_names"][index].as_str().filter(|name| !matches!(*name,"" | "미정"));
        name.map_or_else(|| format!("{}번",index + 1),|name| format!("{}번 {name}",index + 1))
    });
    let plane = port.and_then(|index| descriptor["reference_planes"][index].as_str()).unwrap_or("미정");
    let reference = port.map_or_else(|| "미정".to_owned(),|index| impedance(&descriptor["z0_ohm"][index]));
    let reference_label = if descriptor["z0_frequency_dependent"] == true {"첫 표본 Z0"} else {"자료 Z0"};
    let changed = match summary["current_target_revision"].as_str()
    {
        None => "현재 목표 개정 미기록".to_owned(),
        Some(current) if summary["target_changed"] == true => format!("현재 목표 {current} · 당시와 다름"),
        Some(current) => format!("현재 목표 {current} · 당시와 일치"),
    };
    let refs = |rows: &Value| {
        let lines = array(rows).iter().filter_map(Value::as_str).collect::<Vec<_>>();
        if lines.is_empty() {"미정".to_owned()} else {lines.join(" · ")}
    };
    div().w(px(224.)).flex_none().flex().flex_col().gap_2()
        .child(section_title("당시 목표와 원본"))
        .child(status("target-assessment-original-target",format!("목표 {} · 개정 {}",text(&target["name"]),text(&assessment["target_revision_id"]))))
        .child(status("target-assessment-current-target",changed))
        .child(status("target-assessment-project-revision",format!("평가 입력 개정 {}",text(&evidence["project_revision"]))))
        .child(status("target-assessment-result-revision",format!("자료 입력 개정 {}",text(&source["source_revision"]["id"]))))
        .child(status("target-assessment-result-digest",format!("복소 원본 SHA-256 {}",text(&source["pin"]["dataset_sha256"]))))
        .child(status("target-assessment-port",format!("자료 포트 {port_name} · 기준면 {plane}")))
        .child(status("target-assessment-basis",format!("요청 기준면 {} · {reference_label} {reference}",text(&context["reference_plane"]))))
        .child(status("target-assessment-target-refs",format!("목표 출처 {}",refs(&assessment["source_refs"]))))
        .child(status("target-assessment-data-refs",format!("자료 출처 {}",refs(&descriptor["source_refs"]))))
        .child(status("target-assessment-conditions",format!("제작 조건 {} · 측정 조건 {}",
            recorded(&descriptor["conditions"]["manufacturing"]),recorded(&descriptor["conditions"]["measurement"]))))
        .child(status("target-assessment-digest",format!("평가 원문 SHA-256 {}",text(&summary["entry"]["artifact"]["sha256"]))))
        .when(evidence["target_original_summary"].is_object(),|panel| panel.child(status("target-assessment-original-summary",
            "당시 목표의 전체 원문은 봉인된 평가 파일에 있습니다.".to_owned())))
        .child(status("target-assessment-band",format!("연속 대역 {} · 물리 정확도 {}",
            verification(&assessment["continuous_band_verified"]),verification(&assessment["physics_validated"]))))
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

fn number(value: &Value) -> usize
{
    value.as_u64().unwrap_or_default() as usize
}

fn decision(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("conditional") => "조건부 표본 통과",
        Some("pass") => "통과",
        Some("fail") => "실패",
        _ => "미평가",
    }
}

fn metric(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("s11_db") => "반사 S11",
        Some("radiation_efficiency") => "방사 효율",
        Some("total_efficiency") => "총 효율",
        Some("fractional_bandwidth") => "분수 대역폭",
        _ => text(value),
    }
}

fn quantity(value: &Value, unit: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(),|value| {
        let (value, unit) = if unit == "1" {(value * 100.0,"%")} else {(value,text(unit))};
        let display = scalar(value);
        let short = if display.contains('.') && !display.contains('e')
        {
            display.trim_end_matches('0').trim_end_matches('.')
        }
        else
        {
            &display
        };
        format!("{short} {unit}")
    })
}

fn frequency_unit(maximum: &Value) -> (f64, &'static str)
{
    let maximum = maximum.as_f64().unwrap_or_default();
    match maximum
    {
        value if value >= 1e9 => (1e9,"GHz"),
        value if value >= 1e6 => (1e6,"MHz"),
        value if value >= 1e3 => (1e3,"kHz"),
        _ => (1.0,"Hz"),
    }
}

fn recorded(value: &Value) -> &str
{
    fn has_value(value: &Value) -> bool
    {
        match value
        {
            Value::Null => false,
            Value::String(value) => !matches!(value.as_str(), "" | "unknown" | "missing"),
            Value::Array(values) => values.iter().any(has_value),
            Value::Object(values) => values.get("value_si").or_else(|| values.get("value"))
                .map_or_else(|| values.values().any(has_value),has_value),
            _ => true,
        }
    }
    if has_value(value) {"기록 있음"} else {"미정"}
}

fn verification(value: &Value) -> &str
{
    if value == true {"검증됨"} else {"검증 미확립"}
}
