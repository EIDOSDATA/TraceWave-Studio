//! @brief 해석 조건 편집은 본문에 두고 저장본의 개정과 입력 근거는 속성에서 읽는다.

use super::{ConditionsView, Section, Workspace, condition_card, condition_detail, label, rows, section_title, shown,
    output_review, termination, text, uuid};
use crate::workspace::solver_run::SolverExecution;
use gpui::{Context, Div, FontWeight, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;

impl ConditionsView
{
    /// @brief 작업 영역의 폭에 관계없이 입력 엔티티와 선택 목록을 한 번만 렌더링한다.
    pub(in crate::workspace) fn render(
        &mut self, saved_is_current: bool, execution: Option<&SolverExecution>, window: &Window, cx: &mut Context<Workspace>,
    ) -> (Stateful<Div>, Div, Option<Stateful<Div>>)
    {
        let (editor, actions) = if let Some(draft) = &mut self.grid_draft
        {
            draft.prepare_boundary(window);
            let (fields, actions) = draft.render(self.error.as_deref(), cx);
            (Some(fields), Some(actions))
        }
        else
        {
            if let Some(draft) = &mut self.termination_draft
            {
                draft.prepare_actions(window);
            }
            (self.editor(cx), None)
        };
        let saved = rows(&self.report["saved"]);
        let selected = self.selected.and_then(|id| saved.iter().find(|item| uuid(&item["id"]) == Some(id)));
        let mut sidebar = self.properties(selected, editor.is_some(), saved_is_current);
        let mut body = div().id("solver-conditions-body").w_full().min_w_0().flex().flex_col().gap_3();
        if editor.is_none() && self.error.is_none() && !saved.is_empty()
        {
            body = body.child(self.navigation.tabs(self.section, cx));
        }
        let history = self.history_origin();
        self.review_focus.history.prepare(history, window);
        let show_history = saved.is_empty() && history.is_some();
        if let Some(origin) = history
            && let Some(source) = self.review_focus.history.properties(origin)
        {
            sidebar = div().min_w_0().flex().flex_col().child(source).child(sidebar);
        }
        let title = if show_history
        {
            "해석 조건과 실행 기록"
        }
        else
        {
            self.section.heading()
        };
        let heading = div().id("solver-conditions-heading").accessibility_id("solver-conditions-heading")
            .role(Role::Group).aria_label(title).border_2().border_color(gpui::rgba(0)).rounded(px(3.))
            .focus(|style| style.border_color(rgb(0x1464ce))).child(section_title(title));
        body = body.child(self.focus.track(heading));
        if let Some((_, revision)) = self.pending
        {
            body = body.child(label("solver-condition-pending", format!("새 조건 적용 개정 {revision} · 프로젝트 저장 대기"))
                .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)));
        }
        if let Some(editor) = editor
        {
            return (body.child(editor), sidebar, actions);
        }
        if let Some(error) = &self.error
        {
            let alert = div().id("solver-conditions-error").accessibility_id("solver-conditions-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())
                .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e));
            return (body.child(alert), sidebar, None);
        }

        let controls = saved_is_current && !self.target_comparison.is_open() && !self.historical.is_open();
        if saved.is_empty()
        {
            body = body.child(label("solver-conditions-empty", "저장된 해석 조건이 없습니다.".to_owned()));
            if let Some(origin) = history
            {
                body = body.child(self.review_focus.history.render(origin, None, cx));
            }
        }
        else
        {
            body = body.child(self.navigation.picker(saved, self.offset, self.selected, cx));
        }
        if let Some(condition) = selected
        {
            body = body.child(self.details(condition, saved_is_current, cx));
        }
        let selection = if controls && selected.is_some_and(output_review::supported)
        {
            self.revision().zip(self.selected)
        }
        else
        {
            None
        };
        body = body.child(self.preparation.render(selection, execution, cx));
        if controls
        {
            body = body.child(self.creation.button(cx));
        }
        (body, sidebar, None)
    }

    /// @brief 본문과 속성에서 함께 표시할 수 있는 조회 범위만 허용한다.
    pub(super) fn history_origin(&self) -> Option<(uuid::Uuid, Option<uuid::Uuid>)>
    {
        if self.error.is_some() || self.creation.is_open() || self.grid_draft.is_some()
            || self.termination_draft.is_some() || self.field_draft.is_some()
            || self.radiation_draft.is_some() || self.loss_draft.is_some()
        {
            return None;
        }
        let visible = match self.selected
        {
            Some(_) => self.section == Section::Output,
            None => self.has_runs && rows(&self.report["saved"]).is_empty(),
        };
        visible.then_some((self.revision()?, self.selected))
    }

    /// @brief 기존 편집기의 입력, 오류 위치와 취소 초점 경로를 유지한다.
    fn editor(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let error = self.error.as_deref();
        self.creation.render(cx)
            .or_else(|| self.termination_draft.as_ref().map(|draft| draft.render(error, cx)))
            .or_else(|| self.field_draft.as_ref().map(|draft| draft.render(error, cx)))
            .or_else(|| self.radiation_draft.as_ref().map(|draft| draft.render(error, cx)))
            .or_else(|| self.loss_draft.as_ref().map(|draft| draft.render(error, cx)))
    }

    /// @brief 선택한 저장 조건에서 주파수, 격자 또는 종료·기록 값만 읽는다.
    fn details(&self, condition: &Value, saved_is_current: bool, cx: &mut Context<Workspace>) -> Div
    {
        match self.section
        {
            Section::Frequency =>
            {
                if let Some(history) = self.historical.render(rows(&self.report["results"]), cx)
                {
                    return condition_card(condition).child(history);
                }
                self.frequency.render(condition, &self.target_comparison, &self.historical, cx)
            }
            Section::Grid => condition_detail(condition, rows(&self.report["local_mesh_targets"]), self.preview.as_ref(),
                saved_is_current.then_some((&self.grid_focus, &self.mesh_axes)), cx),
            Section::Output =>
            {
                let edit = saved_is_current.then_some(termination::OutputEdit
                {
                    termination: &self.termination_focus,
                    field: &self.field_focus,
                    radiation: &self.radiation_focus,
                    loss: &self.loss_focus,
                });
                output_review::condition_output(condition, self.revision(), self.preview.as_ref(), &self.review_focus, edit, cx)
            }
        }
    }

    /// @brief 편집 중에도 적용 전 입력과 별개인 저장본의 출처·수량만 표시한다.
    fn properties(&self, selected: Option<&Value>, editing: bool, saved_is_current: bool) -> Div
    {
        let state = if editing
        {
            "편집 중 · 적용 전"
        }
        else if self.pending.is_some() || !saved_is_current
        {
            "저장 대기 · 아래 값은 저장본 기준"
        }
        else if self.target_comparison.is_open() && self.section == Section::Frequency
        {
            "목표 대역 비교 중"
        }
        else if self.historical.is_open() && self.section == Section::Frequency
        {
            "과거 해석 조건 비교 중"
        }
        else if selected.is_some()
        {
            "저장 조건 조회"
        }
        else
        {
            "선택한 조건 없음"
        };
        let sheet = div().min_w_0().flex().flex_col().gap_2().p_3()
            .child(section_title("해석 조건").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(label("solver-conditions-state", state.to_owned()).text_color(rgb(0x1157b3)))
            .child(label("solver-conditions-revision", format!("현재 저장 개정 {}", text(&self.report["revision_id"]))));
        let Some(condition) = selected else
        {
            return sheet;
        };
        let settings = &condition["settings"];
        let outputs = ["radiation", "field_probe", "power_balance"].into_iter()
            .filter(|key| settings[*key].is_object()).count();
        sheet.child(section_title("선택한 저장 조건").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
            .child(label("solver-condition-selected-name", text(&condition["name"]).to_owned()))
            .child(label("solver-condition-selected-id", format!("조건 ID {}", text(&condition["id"]))))
            .child(label("solver-condition-source-revision", format!("조건의 입력 개정 {}", text(&condition["revision_id"]))))
            .child(section_title("격자와 실행 예산").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
            .child(label("solver-conditions-grid-size", format!("최대 셀 크기 {}", shown(&settings["grid_mm"], "mm"))))
            .child(label("solver-conditions-air", format!("공기 여유 {}", shown(&settings["air_padding_mm"], "mm"))))
            .child(label("solver-conditions-max-steps", format!("최대 계산 단계 {}", shown(&settings["max_timesteps"], "단계"))))
            .child(label("solver-conditions-records", format!("추가 출력 기록 {outputs}종")))
            .when(self.section == Section::Output, |sheet|
            {
                let preview = self.preview.as_ref().filter(|_| !editing && saved_is_current);
                sheet.child(output_review::properties(condition, preview))
            })
            .when(outputs > 0, |sheet| sheet.child(label("solver-conditions-cost",
                "출력 기록은 저장 공간과 후처리 비용에 영향을 줍니다.".to_owned())
                .bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)).p_2()))
    }
}
