//! @brief 외부 회로와 고정 부하를 어느 순서로 선택해도 검토 단추로 안내한다.

use gpui::{Context, Div, FocusHandle, div, prelude::*};
use serde_json::Value;
use tracewave_core::Project;

use super::{Source, begin};
use crate::result_view::matching::{MatchingView, Page, show};
use crate::result_view::{Tab, action, action_with_focus, array, source_button, status};
use crate::workspace::{Workspace, control, section_title};

impl MatchingView
{
    /// @brief 두 입력이 모두 있고 검토 단추가 표시되는 화면에서만 초점을 옮긴다.
    pub(in crate::result_view::matching) fn review_target(&self) -> Option<FocusHandle>
    {
        if self.page != Page::Load || self.has_draft()
        {
            return None;
        }
        self.selected()?;
        self.coupling.load.as_ref()?;
        Some(self.begin_focus.handle())
    }

    /// @brief 자료를 다시 읽지 못한 경우 이전 부하로 검토를 계속하지 않는다.
    fn select_load(&mut self, project: &Project, entry: &Value) -> Option<FocusHandle>
    {
        self.coupling.clear_result();
        self.coupling.load = None;
        match Source::open(project, entry)
        {
            Ok(source) =>
            {
                self.coupling.load = Some(source);
                self.notice = None;
                self.review_target()
            }
            Err(error) =>
            {
                self.notice = Some((error.to_string(), true));
                None
            }
        }
    }

    /// @brief 검토 중에는 고정된 입력을 교체하지 않고 초안으로 돌아갈 수 있게 한다.
    fn load_picker(&self, cx: &mut Context<Workspace>) -> Div
    {
        let bar = div().flex().flex_wrap().gap_2();
        if self.coupling.has_draft()
        {
            return bar.child(control("matching-resume-coupling", "결합 검토 계속", 46)
                .on_click(action(cx, |view, _| view.matching.page = Page::Result)));
        }
        let entries = array(&self.library["datasets"]);
        bar.child(control("matching-import-load", "복소 자료 가져오기", 46)
            .on_click(action(cx, |view, _| view.tab = Tab::Import)))
            .children(entries.iter().enumerate().map(|(index, entry)|
            {
                let selected = self.coupling.load.as_ref().is_some_and(|load| load.entry["id"] == entry["id"]);
                let entry = entry.clone();
                source_button(format!("matching-load-{index}"), show(&entry["name"]).to_owned(), 28 + index, selected)
                    .on_click(action_with_focus(cx, move |view, project| view.matching.select_load(project, &entry)))
            }))
    }

    /// @brief 기준면·주파수와 검토 동작을 한곳에 두고 표본과 출처를 이어서 표시한다.
    pub(in crate::result_view::matching) fn render_load(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("고정 부하 선택"))
            .child(self.load_picker(cx));
        let Some(load) = &self.coupling.load else
        {
            return panel.child(status("matching-load-empty", "결합할 고정 복소 자료를 선택하십시오.".to_owned()));
        };
        panel = panel.child(load.conditions());
        if let Some(circuit) = self.selected()
        {
            let expected = &circuit["definition"]["load_reference_plane"];
            let actual = &load.details["descriptor"]["reference_planes"][0];
            let plane_status = match (expected.as_str(), actual.as_str())
            {
                (Some(expected), Some(actual)) if expected == actual => "일치",
                (Some(_), Some(_)) => "불일치",
                _ => "미정",
            };
            let caption = format!("회로 {} · 요구 부하 기준면 {} · 기준면 이름 {plane_status}",
                show(&circuit["name"]), show(expected));
            panel = panel.child(status("matching-load-circuit", caption));
            if !self.has_draft()
            {
                let button = control("matching-begin-coupling", "입력 확인과 결합 검토", 91)
                    .on_click(cx.listener(begin));
                panel = panel.child(self.begin_focus.track(button));
            }
        }
        else
        {
            panel = panel.child(status("matching-load-needs-circuit", "저장된 회로에서 결합할 회로를 선택하십시오.".to_owned()));
        }
        panel.child(load.provenance())
            .child(load.input_samples(&self.load_page_focus, cx))
            .child(load.input_origin())
    }
}
