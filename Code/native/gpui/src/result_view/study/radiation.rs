//! @brief 저장 당시의 직접 방사 비교를 열고 인접 격자와 기록 주파수별로 이동한다.

mod details;

use super::{Selection, StudyView, Tab, Workspace, array, identity, problem, status};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 근거 재확인은 사용자가 요청한 경우에만 수행하고 다른 연구를 선택하면 폐기한다.
pub(super) struct Radiation
{
    trigger: FocusTarget,
    heading: FocusTarget,
    previous: FocusTarget,
    following: FocusTarget,
    close: FocusTarget,
    evidence: Option<Result<Value, String>>,
    position: usize,
}

impl Radiation
{
    /// @brief 원본 실행 단추를 통과한 뒤 근거 영역을 키보드로 탐색한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            trigger: FocusTarget::new(47, window, cx),
            heading: FocusTarget::new(48, window, cx),
            previous: FocusTarget::new(49, window, cx),
            following: FocusTarget::new(50, window, cx),
            close: FocusTarget::new(51, window, cx),
            evidence: None,
            position: 0,
        }
    }

    /// @brief 마지막 표본과 확인된 해시를 함께 해제한다.
    pub(super) fn clear(&mut self)
    {
        self.evidence = None;
        self.position = 0;
    }

    /// @brief 같은 연구의 원본에서 복귀할 때 판정과 두 실행을 다시 확인하고 주파수 순서를 유지한다.
    pub(super) fn reload(&mut self, project: &tracewave_core::Project, report: &Value, selection: Selection)
    {
        let previous = self.evidence.take();
        let position = std::mem::take(&mut self.position);
        let (Some(Ok(previous)), Selection::Native(id)) = (previous, selection) else
        {
            return;
        };
        if identity(&previous["study_id"]) != Some(id) || previous["assessment"] != report["assessment_artifact"]
            || position >= entries(report).len()
        {
            return;
        }
        match project.desktop_radiation_evidence(id)
        {
            Ok(proof) if proof == previous =>
            {
                self.position = position;
                self.evidence = Some(Ok(proof));
            }
            Err(error) => self.evidence = Some(Err(error.to_string())),
            _ => self.clear(),
        }
    }

    /// @brief 원래 연구와 표본이 달라진 뒤 들어온 지연 명령은 처리하지 않는다.
    fn step(&self, study: Uuid, next: usize, cx: &mut Context<Workspace>) -> Div
    {
        let prior = self.position;
        let (target, button) = if next > prior
        {
            (&self.following, control("study-radiation-next", "다음 비교", 50))
        }
        else
        {
            (&self.previous, control("study-radiation-previous", "이전 비교", 49))
        };
        target.track(command(button, cx, move |view, _|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(study))
                || view.study.radiation.position != prior || !matches!(view.study.radiation.evidence, Some(Ok(_)))
                || next >= entries(&view.study.report).len()
            {
                return None;
            }
            view.study.radiation.position = next;
            Some(view.study.radiation.heading.handle())
        }))
    }
}

/// @brief 비교가 실제로 게시된 주파수만 원래 순서대로 반환한다.
fn entries(report: &Value) -> Vec<(&Value, &Value)>
{
    array(&report["assessment"]["comparisons"]).iter().flat_map(|pair|
    {
        array(&pair["radiation"]["frequencies"]).iter().map(move |row| (pair, row))
    }).collect()
}

impl StudyView
{
    /// @brief 미게시 과거 연구에 새 기준을 끼워 넣거나 현재 초안의 수치로 덮어쓰지 않는다.
    pub(super) fn radiation_panel(&self, cx: &mut Context<Workspace>) -> Div
    {
        let Some(Selection::Native(id)) = self.selected else
        {
            return div();
        };
        let rows = entries(&self.report);
        if rows.is_empty()
        {
            return div();
        }
        let shown = self.radiation.evidence.is_some();
        let title = if shown
        {
            "방사 기준 대조 닫기"
        }
        else
        {
            "원래 방사 기준과 대조"
        };
        let button = control("study-radiation-details", title, 47).aria_expanded(shown);
        let toggle = command(button, cx, move |view, project|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(id))
                || view.study.radiation.evidence.is_some() != shown
            {
                return None;
            }
            let current = &mut view.study;
            if shown
            {
                current.radiation.clear();
                return Some(current.radiation.trigger.handle());
            }
            let checked = project.desktop_radiation_evidence(id).map_err(|error| error.to_string()).and_then(|proof|
            {
                if identity(&proof["study_id"]) != Some(id) || proof["assessment"] != current.report["assessment_artifact"]
                {
                    return Err("연구 판정이 바뀌었습니다. 저장한 보고서를 다시 여십시오.".to_owned());
                }
                Ok(proof)
            });
            current.radiation.evidence = Some(checked);
            Some(current.radiation.heading.handle())
        });
        let review = &self.radiation;
        let panel = div().min_w_0().w_full().flex().flex_col().gap_2().child(review.trigger.track(toggle));
        let Some(result) = &review.evidence else
        {
            return panel;
        };
        let position = review.position;
        let label = format!("NF2FF 원본과 당시 허용차 · 비교 {}번 · 총 {}건", position + 1, rows.len());
        let heading = div().id("study-radiation-heading").accessibility_id("study-radiation-heading")
            .role(Role::Group).aria_label(label.clone()).pl_2().border_l_2().border_color(rgb(0xd5deea))
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xf0f5fc))).child(label);
        let panel = panel.child(review.heading.track_section(heading));
        let close = control("study-radiation-close", "대조를 닫고 연구로 돌아가기", 51);
        let close = review.close.track(command(close, cx, move |view, _|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(id))
                || view.study.radiation.evidence.is_none()
            {
                return None;
            }
            view.study.radiation.clear();
            Some(view.study.radiation.trigger.handle())
        }));
        let proof = match result
        {
            Ok(value) => value,
            Err(error) =>
            {
                let message = format!("{error} 방사 대조를 표시할 수 없습니다. 원본을 확인한 뒤 연구를 다시 여세요.");
                return panel.child(problem("study-radiation-error", &message)).child(close);
            }
        };
        let Some(&(pair, row)) = rows.get(position) else
        {
            return panel.child(problem("study-radiation-error", "선택한 비교 표본이 없습니다.")).child(close);
        };
        panel.child(div().flex().flex_wrap().gap_2()
                .when(position > 0, |bar| bar.child(review.step(id, position - 1, cx)))
                .when(position + 1 < rows.len(), |bar| bar.child(review.step(id, position + 1, cx))))
            .child(details::render(&self.report, proof, pair, row))
            .child(status("study-radiation-scope",
                "기록된 인접 격자와 기준 수지의 수치 대조입니다. 독립 손실 적분과 제작·실측 검증은 별도입니다.".to_owned()))
            .child(close)
    }
}
