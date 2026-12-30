//! @brief 평가에 봉인한 목표 원문을 고정 해시로 다시 읽고 페이지별로 이동한다.

use super::{TargetAssessmentView, Workspace, command, control, number, section_title, status, text};
use gpui::{Context, Div, FocusHandle, Role, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;

impl TargetAssessmentView
{
    /// @brief 읽기 실패 시 이전 원문을 다음 페이지로 오해하지 않도록 원문 표시를 닫는다.
    pub(super) fn read_original(&mut self, project: &Project, source: &Value, offset: usize) -> Option<FocusHandle>
    {
        let id = self.selected.filter(|_| self.summary.is_object())?;
        match project.read_desktop_target_original(&source["source"], &source["pin"], id, offset)
        {
            Ok(page) =>
            {
                self.controls.replace_original();
                self.original = Some(page);
                self.error = None;
                Some(self.original_body.handle())
            }
            Err(error) =>
            {
                self.reject(id, super::recovery::Request::Original { offset }, error.to_string());
                Some(self.failure.handle())
            }
        }
    }

    /// @brief 원문을 닫으면 같은 평가의 열기 버튼으로 돌아간다.
    pub(super) fn original_controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let label = if self.original.is_some()
        {
            "목표 원문 닫기"
        }
        else
        {
            "목표 원문 보기"
        };
        let button = control("target-assessment-original-open", label, 67)
            .aria_expanded(self.original.is_some());
        let request = self.controls.original;
        self.original_button.track(command(button, cx, move |view, project|
        {
            let assessment = &mut view.target_assessment;
            if !assessment.readable(view.tab) || assessment.controls.original != request
            {
                return None;
            }
            if assessment.original.take().is_some()
            {
                assessment.controls.replace_original();
                return Some(assessment.original_button.handle());
            }
            assessment.read_original(project, &view.detail, 0)
        }))
    }

    /// @brief 원문 크기와 관계없이 해시와 문자 범위부터 키보드로 읽을 수 있다.
    pub(super) fn original_panel(&self, original: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let request = self.controls.original;
        let navigation = [("target-original-prev", "이전 원문", "previous_offset"),
            ("target-original-next", "다음 원문", "next_offset")];
        let controls = navigation.into_iter().enumerate().filter_map(|(index, (id, title, key))|
        {
            let offset = original[key].as_u64()? as usize;
            let button = control(id, title, 69 + index as isize);
            Some(self.original_pages[index].track(command(button, cx, move |view, project|
            {
                let assessment = &mut view.target_assessment;
                if !assessment.readable(view.tab) || assessment.controls.original != request
                {
                    return None;
                }
                assessment.read_original(project, &view.detail, offset)
            })))
        });
        let body = div().id("target-original-body").accessibility_id("target-original-body").role(Role::Group)
            .aria_label("봉인한 목표의 원문").flex().flex_col().min_w_0().gap_2().p_2()
            .border_2().border_color(rgb(0xd0d8e3)).focus(|style| style.border_color(rgb(0x1464ce)))
            .child(section_title("봉인한 당시 목표"))
            .child(status("target-original-revision", format!("목표 개정 {}", text(&original["target_revision_id"]))))
            .child(status("target-original-hash", format!("원문 SHA-256 {}", text(&original["sha256"]))))
            .child(status("target-original-page", format!("JSON 표시 {}~{}번째 글자 · 총 {}자",
                number(&original["offset"]) + 1, number(&original["end"]), number(&original["total"]))));
        div().min_w_0().flex().flex_col().gap_2()
            .child(self.original_body.track(body))
            .child(div().flex().flex_wrap().gap_2().children(controls))
            .child(status("target-original-content", text(&original["text"]).to_owned()).font_family("Consolas"))
    }
}
