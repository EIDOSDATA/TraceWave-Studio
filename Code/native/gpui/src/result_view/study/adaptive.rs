//! @brief 세분화 예산과 실제 전계 결정의 종료 사유를 고정 격자 판정과 나누어 제시한다.

use super::{Selection, StudyView, Tab, Workspace, array, ghz, identity, metric, problem, status};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

mod registration;

/// @brief 사용자가 근거를 열었을 때만 봉인 전계 원문을 읽는다.
pub(super) struct Adaptive
{
    button: FocusTarget,
    heading: FocusTarget,
    close: FocusTarget,
    create: FocusTarget,
    generation: Uuid,
    draft: Option<registration::Draft>,
    result: Option<Result<Value, String>>,
}

impl Adaptive
{
    /// @brief 원본 실행 명령 뒤에서 영역과 예산을 키보드로 조회한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            button: FocusTarget::new(47, window, cx),
            heading: FocusTarget::new(48, window, cx),
            close: FocusTarget::new(49, window, cx),
            create: FocusTarget::new(50, window, cx),
            generation: Uuid::new_v4(),
            draft: None,
            result: None,
        }
    }

    /// @brief 원본에서 같은 연구로 복귀할 때 게시 판정과 실행이 일치하는 경우에만 새로 검증한다.
    pub(super) fn reload(&mut self, project: &tracewave_core::Project, report: &Value, selection: Selection)
    {
        self.generation = Uuid::new_v4();
        let Some(Ok(previous)) = self.result.take() else
        {
            return;
        };
        if let Selection::Native(id) = selection
        {
            if identity(&previous["study_id"]) == Some(id) && previous["assessment"] == report["assessment_artifact"]
            {
                self.result = Some(project.desktop_adaptive_evidence(id).map_err(|error| error.to_string()));
            }
        }
    }
}

impl StudyView
{
    /// @brief 계획과 당시 판정이 함께 있을 때만 근거 확인을 제안한다.
    pub(super) fn adaptive_panel(&self, cx: &mut Context<Workspace>) -> Div
    {
        let Some(Selection::Native(id)) = self.selected else
        {
            return div();
        };
        let setup = &self.report["specification"]["field_adaptive"];
        if !setup.is_object() || !self.report["assessment"]["adaptive_mesh_decision"].is_object()
        {
            return div();
        }
        let generation = self.adaptive.generation;
        let shown = self.adaptive.result.is_some();
        let title = if shown
        {
            "전계 세분화 근거 접기"
        }
        else
        {
            "전계 세분화 근거 확인"
        };
        let toggle = control("study-adaptive-details", title, 47).aria_expanded(shown);
        let button = command(toggle, cx, move |view, project|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(id))
                || view.study.adaptive.result.is_some() != shown || view.study.adaptive.generation != generation
                || view.registering_field_study()
            {
                return None;
            }
            let current = &mut view.study;
            current.adaptive.generation = Uuid::new_v4();
            if shown
            {
                current.adaptive.result = None;
                return Some(current.adaptive.button.handle());
            }
            let result = project.desktop_adaptive_evidence(id).map_err(|error| error.to_string()).and_then(|result|
            {
                if identity(&result["study_id"]) != Some(id) || result["assessment"] != current.report["assessment_artifact"]
                {
                    return Err("연구 또는 게시 판정이 바뀌었습니다. 목록에서 다시 선택하십시오.".to_owned());
                }
                Ok(result)
            });
            current.adaptive.result = Some(result);
            Some(current.adaptive.heading.handle())
        });
        let panel = div().min_w_0().w_full().flex().flex_col().gap_2().child(self.adaptive.button.track(button));
        let Some(result) = &self.adaptive.result else
        {
            return panel;
        };
        let heading = div().id("study-adaptive-heading").accessibility_id("study-adaptive-heading")
            .role(Role::Group).aria_label("봉인한 전계 영역과 반복 예산")
            .border_l_2().border_color(rgb(0xd5deea)).pl_2()
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xf0f5fc)))
            .child("봉인한 전계 영역과 반복 예산");
        let panel = panel.child(self.adaptive.heading.track_section(heading));
        let close = control("study-adaptive-close", "근거 닫고 연구로 돌아가기", 49);
        let close = self.adaptive.close.track(command(close, cx, move |view, _|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(id))
                || view.study.adaptive.generation != generation || view.registering_field_study()
            {
                return None;
            }
            let _ = view.study.adaptive.result.take()?;
            view.study.adaptive.generation = Uuid::new_v4();
            Some(view.study.adaptive.button.handle())
        }));
        let data = match result
        {
            Ok(data) => data,
            Err(error) =>
            {
                let message = format!("{error} 전계 근거를 표시할 수 없습니다. 원본을 확인한 뒤 연구를 다시 여세요.");
                return panel.child(problem("study-adaptive-error", &message)).child(close);
            }
        };
        let limits = &setup["limits"];
        let region = &setup["physical_region"];
        let stop = &self.report["assessment"]["adaptive_mesh_decision"];
        let rules = format!("반복 상한 {}회 · 회당 규칙 {}개 · 변화 기준 분율 {}",
            count(&limits["max_rounds"]), count(&limits["max_rules"]), metric(&limits["threshold_fraction"], ""));
        let budget = format!("메모리 상한 {} MiB · 복소 S11 차이 한도 {}",
            count(&limits["memory_limit_mib"]), metric(&limits["max_s11_complex_delta"], ""));
        panel.child(status("study-adaptive-outcome", conclusion(&stop["reason"]).to_owned())
                .text_color(rgb(0x20344c)))
            .child(status("study-adaptive-region", region_text(region)))
            .child(status("study-adaptive-rules", rules))
            .child(status("study-adaptive-budget", budget))
            .child(status("study-adaptive-seed", format!("기준 실행 {}", text(&setup["seed"]["artifact_id"]))))
            .child(status("study-adaptive-hash", format!("기준 전계 SHA-256 {}", text(&setup["seed_field"]["sha256"]))))
            .children(array(&data["decisions"]).iter().enumerate().map(|(i, record)| decision(i, record)))
            .child(status("study-adaptive-scope",
                "단일 급전의 공통 주파수에서 비교한 복소 S11만 해당합니다. 방사·손실과 물리 검증은 별도입니다.".to_owned()))
            .child(div().flex().items_center().flex_wrap().gap_2().child(close)
                .child(self.adaptive.create.track(registration::open_button(id, generation, cx))))
    }
}

/// @brief 주파수와 물리 단면을 나타내며 좌표가 같은 한 점도 정상적으로 표시한다.
fn region_text(region: &Value) -> String
{
    let bounds = ["x", "y", "z"].into_iter().filter_map(|axis|
    {
        let [left, right] = array(&region["bounds_mm"][axis]) else
        {
            return None;
        };
        if left == right
        {
            return Some(format!("{axis} = {}", metric(left, " mm")));
        }
        Some(format!("{axis} {}–{} mm", metric(left, ""), metric(right, "")))
    }).collect::<Vec<_>>().join(" · ");
    let monitor = match region["monitor_id"].as_str()
    {
        Some("probe_electric") => "전계 탐침",
        Some("electric") => "전계 기록",
        _ => text(&region["monitor_id"]),
    };
    format!("{monitor} · 전기장 {} · {} · {} = {}\n선택 범위 · {bounds}",
        text(&region["component"]), ghz(&region["frequency_hz"]), text(&region["normal_axis"]),
        metric(&region["plane_mm"], " mm"))
}

/// @brief 정수 바이트를 MiB 한도와 구별하며 미기록 후보는 격자 0개로 표시하지 않는다.
fn decision(index: usize, row: &Value) -> Div
{
    let level = count(&row["level"]);
    let points = format!("수준 {level} · 격자점 {} · 대상 구간 {} · 추가한 규칙 {}",
        count(&row["source_points"]), count(&row["eligible"]), count(&row["rules"]));
    let predicted = match (row["next_points"].as_u64(), row["predicted_bytes"].as_u64())
    {
        (Some(next), Some(bytes)) => format!("다음 격자점 {next}개 · 예상 {bytes}바이트 · {:.3} MiB", bytes as f64 / 1048576.),
        _ => "다음 격자 예측값 미기록".to_owned(),
    };
    div().min_w_0().flex().flex_col().gap_1().p_2().bg(rgb(0xf4f7fb))
        .child(status(format!("study-adaptive-level-{index}"), points))
        .child(status(format!("study-adaptive-estimate-{index}"), predicted))
        .child(status(format!("study-adaptive-run-{index}"), format!("선택한 전계 실행 {}", text(&row["run"]))))
        .child(status(format!("study-adaptive-proof-{index}"), format!("결정 SHA-256 {}", text(&row["proof"]))))
}

/// @brief 기준 충족과 세분화 미실행을 구별한다.
fn conclusion(reason: &Value) -> &'static str
{
    match reason.as_str()
    {
        Some("stability_reached") => "공통 주파수의 복소 S11 기준 충족",
        Some("no_eligible_change") => "추가 격자 대상 구간 없음 · 수렴 미확립",
        Some("memory_limit") => "다음 격자의 예상 메모리 상한 초과 · 수렴 미확립",
        Some("round_limit") => "반복 상한 도달 · 수렴 미확립",
        Some("rule_limit") => "세분화 규칙 상한 도달 · 수렴 미확립",
        Some("unchanged_mesh") => "격자 변화 없음 · 수렴 미확립",
        Some("solver_resource_limit") => "해석 자원 상한 도달 · 수렴 미확립",
        _ => "종료 근거 미기록",
    }
}

/// @brief 기록하지 않은 식별자를 임의 문자열로 대체하지 않는다.
fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

/// @brief 횟수와 격자점 수는 정수만 사용한다.
fn count(value: &Value) -> String
{
    value.as_u64().map_or_else(|| "미기록".to_owned(), |n| n.to_string())
}

#[cfg(test)]
mod tests
{
    use super::{conclusion, count, region_text};
    use serde_json::{Value, json};

    /// @brief 한 점 선택과 메모리 초과를 S11 허용차 충족으로 표시하지 않는다.
    #[test]
    fn stopped_without_a_second_mesh_is_not_convergence()
    {
        for reason in ["no_eligible_change", "memory_limit", "round_limit", "rule_limit", "unchanged_mesh", "solver_resource_limit"]
        {
            assert!(conclusion(&json!(reason)).contains("미확립"));
        }
        assert_eq!(conclusion(&Value::Null), "종료 근거 미기록");
        assert_eq!(count(&Value::Null), "미기록");
        assert_eq!(count(&json!(0)), "0");
    }

    /// @brief 같은 좌표의 선택도 구간을 넓히지 않고 그대로 표시한다.
    #[test]
    fn single_point_does_not_expand_the_region()
    {
        let text = region_text(&json!({"frequency_hz":3e9,"normal_axis":"z","plane_mm":0.75,
            "bounds_mm":{"x":[4.0,4.0],"y":[3.25,3.25]}}));
        assert!(text.contains("3 GHz · z = 0.75 mm"));
        assert!(text.contains("x = 4 mm · y = 3.25 mm"));
    }
}
