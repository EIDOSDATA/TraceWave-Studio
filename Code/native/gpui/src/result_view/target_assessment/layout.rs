//! @brief 저장한 평가와 현재 목표를 구분하고 원본 증거는 오른쪽 속성에 둔다.

use super::{TargetAssessmentView, Workspace, array, command, criterion_table, decision, frequency_band,
    impedance, named_control, recorded, review, section_title, status, text, verification};
use crate::result_view::{power, source_conditions};
use gpui::{Context, Div, FontWeight, Role, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 목표 개정과 프로젝트 개정은 서로 다른 식별자이므로 각각 같은 종류끼리만 비교한다.
pub(super) fn revision_notice(summary: &Value, source: &Value) -> (String, bool)
{
    if !summary.is_object()
    {
        return ("저장된 평가를 열어 당시 목표와 결과의 입력 개정을 확인하십시오.".to_owned(), false);
    }
    let assessment = &summary["assessment"];
    let target = assessment["target_revision_id"].as_str();
    let current = summary["current_target_revision"].as_str();
    let input = assessment["evidence"]["project_revision"].as_str();
    let result = source["source_revision"]["id"].as_str();
    let (goal, changed) = match (target, current)
    {
        (Some(a), Some(b)) if a == b => ("현재 목표와 당시 목표의 개정이 같습니다.", false),
        (Some(_), Some(_)) => ("현재 목표가 달라져 당시 목표의 판정을 표시합니다.", true),
        _ => ("현재 목표와 당시 목표의 개정을 대조할 수 없습니다.", true),
    };
    let data = match (input, result)
    {
        (Some(a), Some(b)) if a == b => "평가와 자료의 입력 개정이 같습니다.",
        (Some(_), Some(_)) => "평가와 자료의 입력 개정이 다릅니다.",
        _ => "평가와 자료의 입력 개정을 대조할 수 없습니다.",
    };
    (format!("{goal} {data}"), changed || input.is_none() || input != result)
}

impl TargetAssessmentView
{
    /// @brief 평가 작성 중에는 원본을 바꾸는 목록과 다른 분석 탭을 표시하지 않는다.
    pub(in crate::result_view) fn editor(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let draft = self.draft.as_ref()?;
        Some(self.body(cx).child(draft.render(cx)))
    }

    fn body(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().min_w_0().flex().flex_col().gap_3().p_2().bg(rgb(0xffffff))
            .when_some(self.error.as_ref(), |body, error|
            {
                if let Some(pending) = &self.pending
                {
                    return body.child(self.recovery(pending, error, cx));
                }
                let alert = div().id("target-assessment-error").accessibility_id("target-assessment-error")
                    .role(Role::Alert).aria_label(error.clone()).bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                    .p_2().child(error.clone());
                body.child(self.failure.track(alert))
            })
    }

    /// @brief 평가 목록을 현재 결과의 하위 선택으로 제시하고 표본은 판정 근거 아래에 둔다.
    pub(in crate::result_view) fn render(&self, source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let (message, changed) = revision_notice(&self.summary, source);
        let notice = div().id("target-assessment-revision-check").accessibility_id("target-assessment-revision-check")
            .role(Role::Group).aria_label(message.clone()).border_2().border_color(gpui::rgba(0))
            .bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)).text_sm().p_2()
            .when(changed, |notice| notice.bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)))
            .focus(|style| style.border_color(rgb(0x20344c))).child(message);
        let mut body = self.body(cx)
            .when(self.pending.is_none(), |body| body.child(self.entry.track(notice)))
            .child(self.list(source, cx))
            .when_some(self.notice.as_ref(), |body, message|
            {
                body.child(status("target-assessment-notice", message.clone()))
            });
        let report = &self.summary["assessment"];
        let loaded = report.is_object();
        if loaded
        {
            let name = text(&self.summary["entry"]["name"]);
            body = body.child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                .child(status("target-assessment-summary", format!("{name} · {}", decision(&report["status"])))
                    .font_weight(FontWeight::SEMIBOLD))
                .when_some(frequency_band(report), |bar, span|
                {
                    bar.child(status("target-assessment-band-range", span))
                }))
                .child(criterion_table("저장된 목표별 판정", array(&report["criteria"])));
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        if loaded
        {
            actions = actions.child(self.original_controls(cx));
        }
        if source["source"]["kind"] == "network"
        {
            actions = actions.child(review::buttons(&self.launch, &self.reevaluate, loaded, cx));
        }
        else if source["source"]["kind"] == "solver"
        {
            actions = actions.child(review::solver_button(&self.launch, cx));
        }
        body = body.child(div().id(format!("target-original-area-{}", self.controls.original)).flex().flex_col().gap_2().child(actions)
            .when_some(self.original.as_ref(), |area, original| area.child(self.original_panel(original, cx))));
        if !loaded
        {
            return body;
        }
        body.child(status("target-assessment-preservation",
            "재평가하면 새 판정 기록이 생깁니다. 당시 목표와 결과는 그대로 남습니다.".to_owned()))
            .child(self.sample_table(report, cx).id(format!("target-assessment-table-{}", self.controls.samples)))
    }

    fn list(&self, source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let entries = array(&source["historical_assessments"]);
        let panel = div().flex().flex_wrap().items_center().gap_2()
            .child(section_title("저장된 평가").text_sm().font_weight(FontWeight::SEMIBOLD));
        if entries.is_empty()
        {
            let label = if source.is_object()
            {
                "선택한 결과에 저장된 평가가 없습니다."
            }
            else
            {
                "결과 원본을 먼저 선택하십시오."
            };
            return panel.child(status("target-assessment-empty", label.to_owned()));
        }
        panel.children(entries.iter().enumerate().filter_map(|(index, entry)|
        {
            let id = Uuid::parse_str(entry["id"].as_str()?).ok()?;
            let title = text(&entry["name"]);
            let button = named_control(format!("target-assessment-{index}"), title.to_owned(), 37)
                .max_w_full().when(self.selected == Some(id), |button|
                {
                    button.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                        .aria_label(format!("{title} · 선택됨"))
                });
            Some(command(button, cx, move |view, project|
            {
                let assessment = &mut view.target_assessment;
                assessment.open(project, &view.detail, id);
                Some(assessment.focus_after_read())
            }))
        }))
    }

    /// @brief 평가를 열기 전에는 선택한 결과의 기준을, 연 뒤에는 그 판정에 봉인된 입력을 표시한다.
    pub(in crate::result_view) fn properties(&self, source: &Value, identity: Div) -> Div
    {
        let panel = div().id("target-assessment-properties").accessibility_id("target-assessment-properties")
            .role(Role::Group).aria_label("목표 평가 조건").w_full().min_w_0();
        let panel = if self.summary.is_object()
        {
            panel.child(provenance(&self.summary, source))
        }
        else
        {
            panel.child(source_conditions("target", source, identity, power::reference(&source["descriptor"]))
                .w_full().border_0().bg(rgb(0xffffff)))
        };
        div().min_w_0().child(panel)
    }
}

/// @brief 평가와 자료의 입력 개정, 기준면, 검증 상태를 서로 구분해 읽는다.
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
    let reference_label = if descriptor["z0_frequency_dependent"] == true
    {
        "첫 표본 Z0"
    }
    else
    {
        "자료 Z0"
    };
    let changed = match summary["current_target_revision"].as_str()
    {
        None => "현재 목표 개정 미기록".to_owned(),
        Some(current) if summary["target_changed"] == true => format!("현재 목표 {current} · 당시와 다름"),
        Some(current) => format!("현재 목표 {current} · 당시와 일치"),
    };
    let refs = |rows: &Value|
    {
        let lines = array(rows).iter().filter_map(Value::as_str).collect::<Vec<_>>();
        if lines.is_empty()
        {
            return "미정".to_owned();
        }
        lines.join(" · ")
    };
    div().w_full().min_w_0().flex().flex_col().gap_2().p_3()
        .child(section_title("당시 목표와 원본").text_sm().font_weight(FontWeight::SEMIBOLD))
        .child(status("result-selection", text(&source["label"]).to_owned()))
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
