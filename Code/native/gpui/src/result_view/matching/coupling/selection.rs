//! @brief 고정 부하의 원문 검토와 외부 회로 검토를 구분하고 양쪽 패널에서 같은 선택을 유지한다.

use super::{Source, View, begin, number, samples, PAGE_SIZE};
use crate::result_view::matching::{MatchingView, Page, show};
use crate::result_view::{Tab, array, source_button, status, table_with_spans, workbench::command};
use crate::workspace::{Workspace, control, section_title};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Role, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Error, Project, Result};

mod checks;
mod navigation;
#[cfg(test)]
mod tests;
pub(in crate::result_view::matching) use navigation::Controls;

/// @brief 사용자가 고른 항목과 화면에 불러온 고정 자료가 같은 개정의 같은 등록 사본인지 확인한다.
fn inspect(project: &Project, load: &Source) -> Result<Value>
{
    let source = &load.details["source"];
    let pin = &load.details["pin"];
    let checked = project.inspect_desktop_matching_input(source, pin)?;
    if load.entry["id"] != source["dataset_id"] || checked["count"] != load.page["total"]
    {
        return Err(Error::Integrity("고정 입력과 선택한 부하의 ID 또는 표본 수가 다릅니다."));
    }
    Ok(checked)
}

impl View
{
    /// @brief 원문과 해시를 대조해 고정한 실제 부하 이름만 회로 구성에 제공한다.
    pub(in crate::result_view::matching) fn load_name(&self) -> Option<&str>
    {
        self.load.as_ref()?.entry["name"].as_str()
    }

    /// @brief 결합 결과에서 반환한 부하도 입력 목록에서 선택한 부하와 같은 원문 대조를 거친다.
    pub(in crate::result_view::matching::coupling) fn install_verified_load(&mut self, project: &Project, load: Source) -> Result<()>
    {
        let report = inspect(project, &load)?;
        self.renew_input();
        self.input_report = report;
        self.load = Some(load);
        Ok(())
    }

    /// @brief 원문 재검사에 실패한 부하를 사용한 경우에만 열어 둔 결과도 화면에서 내린다.
    fn reject_current_input(&mut self)
    {
        if let (Some(load), Some(stored)) = (&self.load, &self.stored)
            && load.details["source"] == stored.load.details["source"]
        {
            self.clear_result();
        }
        self.clear_load();
    }

    /// @brief 등록 원문과 연결을 끊되 이미 저장한 결합 결과나 사용자 초안을 삭제하지 않는다.
    pub(in crate::result_view::matching) fn clear_load(&mut self)
    {
        self.renew_input();
        self.input_report = Value::Null;
        self.load = None;
        if let Some(draft) = &mut self.draft
        {
            draft.review = None;
        }
    }

    /// @brief 다른 개정을 열면 옛 개정의 입력을 현재 개정의 부하로 오인하지 않는다.
    pub(in crate::result_view::matching) fn follow_library(&mut self, revision: &Value)
    {
        if self.load.as_ref().is_some_and(|load| load.details["source"]["revision_id"] != *revision)
        {
            self.clear_load();
        }
    }
}

impl MatchingView
{
    /// @brief 두 입력을 어느 순서로 선택하든 검토 단추가 있는 경우에만 초점을 옮긴다.
    pub(in crate::result_view::matching) fn review_target(&self) -> Option<FocusHandle>
    {
        if self.page != Page::Load || self.has_draft()
        {
            return None;
        }
        self.selected()?;
        self.coupling.load.as_ref()?;
        if self.circuit_blocker().is_some()
        {
            return Some(self.input_controls.check.handle());
        }
        Some(self.begin_focus.handle())
    }

    /// @brief 검증 실패 시 화면이나 검토 진입점에 이전 자료가 남지 않도록 한다.
    pub(in crate::result_view::matching) fn rejected_load(&mut self, error: Error) -> Option<FocusHandle>
    {
        self.coupling.clear_load();
        self.notice = Some((error.to_string(), true));
        Some(self.load_focus.handle())
    }

    /// @brief 같은 입력을 다시 선택하면 원본을 대조하고 읽던 페이지를 보존한다.
    fn select_load(&mut self, project: &Project, entry: &Value) -> Option<FocusHandle>
    {
        let repeated = self.coupling.load.as_ref().filter(|load| load.entry == *entry);
        let rechecking = repeated.is_some();
        let offset = repeated.map_or(0, |load| number(&load.page["offset"]));
        let result = Source::open(project, entry).and_then(|mut load|
        {
            if let Some(prior) = repeated
            {
                if prior.details["pin"] != load.details["pin"]
                {
                    return Err(Error::Conflict("선택한 고정 복소 자료의 원본이 바뀌었습니다."));
                }
                if offset > 0
                {
                    load.page = samples(project, &load.details, offset, PAGE_SIZE)?;
                }
            }
            Ok(load)
        });
        let result = result.and_then(|load| self.coupling.install_verified_load(project, load));
        if let Err(error) = result
        {
            if rechecking
            {
                self.coupling.reject_current_input();
            }
            return self.rejected_load(error);
        }
        self.coupling.clear_result();
        self.notice = None;
        self.review_target().or_else(|| Some(self.input_controls.check.handle()))
    }

    /// @brief 사용자 초안을 남기고 다른 화면을 살펴본 후 결합 검토로 복귀할 수 있게 한다.
    pub(in crate::result_view::matching) fn load_picker(&self, cx: &mut Context<Workspace>) -> Div
    {
        let bar = div().flex().flex_wrap().gap_1();
        if self.coupling.has_draft()
        {
            let generation = self.coupling.input_generation;
            return bar.child(command(control("matching-resume-coupling", "결합 검토 계속", 46), cx, move |view, _|
            {
                if view.tab != Tab::Matching || view.matching.page != Page::Load
                    || !view.matching.coupling.has_draft() || view.matching.coupling.input_generation != generation
                {
                    return None;
                }
                view.matching.coupling.renew_input();
                view.matching.page = Page::Result;
                Some(view.matching.result_focus.handle())
            }));
        }
        let entries = array(&self.library["datasets"]);
        bar.child(command(control("matching-import-load", "복소 자료 가져오기", 46), cx, |view, project|
            {
                view.tab = Tab::Import;
                view.load_view(project);
                view.chart_handle()
            }))
            .children(entries.iter().enumerate().map(|(index, entry)|
            {
                let selected = self.coupling.load.as_ref().is_some_and(|load| load.entry["id"] == entry["id"]);
                let entry = entry.clone();
                let button = source_button(format!("matching-load-{index}"), show(&entry["name"]).to_owned(), 28 + index, selected);
                let button = command(button, cx, move |view, project| view.matching.select_load(project, &entry));
                if let Some(target) = self.input_controls.loads.get(index)
                {
                    target.track(button)
                }
                else
                {
                    div().child(button)
                }
            }))
    }

    /// @brief 조건 대조를 누르거나 계산 검토로 넘어갈 때 입력 원문을 다시 확인한다.
    pub(in crate::result_view::matching) fn recheck_load(&mut self, project: &Project) -> Result<()>
    {
        let load = self.coupling.load.as_ref().ok_or(Error::Conflict("고정 부하를 선택하십시오."))?;
        match inspect(project, load)
        {
            Ok(report) => self.coupling.input_report = report,
            Err(error) =>
            {
                self.coupling.reject_current_input();
                return Err(error);
            }
        }
        Ok(())
    }

    /// @brief 제공된 입력을 표시하되 현재 개정에 적용되는 검토만 따로 시작한다.
    pub(in crate::result_view::matching) fn render_load(&self, cx: &mut Context<Workspace>) -> impl IntoElement
    {
        let generation = self.coupling.input_generation;
        let mut panel = div().id(format!("matching-input-{generation}")).flex().flex_col().min_w_0().gap_1();
        let policy = status("matching-load-policy", "입력 출처 · 저장한 복소 자료의 원래 주파수, 기준면, Z0 사용".to_owned());
        let Some(load) = &self.coupling.load else
        {
            let prompt = if self.coupling.has_draft()
            {
                "고정 복소 자료 확인 필요 · 「결합 검토 계속」에서 원본을 다시 확인하십시오."
            }
            else
            {
                "결합할 고정 복소 자료를 선택하십시오."
            };
            return panel.children(self.notice_element())
                .child(status("matching-load-empty", prompt.to_owned()).bg(rgb(0xfff6e8)).p_1())
                .when(!self.coupling.has_draft(), |row| row.child(self.load_picker(cx)))
                .child(policy).child(checks::requirements(None, None));
        };
        let plane = checks::plane_status(self.selected(), load);
        panel = panel.when(!self.coupling.has_draft(), |row| row.child(self.load_picker(cx)))
            .child(policy).child(load.conditions());
        if let Some(circuit) = self.selected()
        {
            let expected = &circuit["definition"]["load_reference_plane"];
            let caption = format!("회로 {} · 요구 부하 기준면 {} · 기준면 이름 {plane}", show(&circuit["name"]), show(expected));
            panel = panel.child(status("matching-load-circuit", caption));
        }
        else
        {
            panel = panel.child(status("matching-load-needs-circuit", "저장된 회로에서 결합할 회로를 선택하십시오.".to_owned()));
        }
        if !self.has_draft()
        {
            let verify = command(control("matching-load-recheck", "입력 원문 다시 확인", 90), cx, move |view, project|
            {
                let matching = &mut view.matching;
                if matching.page != Page::Load || matching.has_draft() || matching.coupling.input_generation != generation
                {
                    return None;
                }
                if let Err(error) = matching.recheck_load(project)
                {
                    return matching.rejected_load(error);
                }
                matching.notice = Some(("고정 입력을 다시 확인했습니다. 회로 계산은 수행하지 않았습니다.".to_owned(), false));
                Some(matching.input_controls.check.handle())
            });
            let mut actions = div().flex().flex_wrap().gap_2().child(self.input_controls.recheck.track(verify));
            if self.selected().is_some() && self.circuit_blocker().is_none()
            {
                let start = Rc::new(cx.listener(move |view, _: &(), window, cx| begin(view, generation, window, cx)));
                let click = start.clone();
                let button = control("matching-begin-coupling", "입력 확인과 결합 검토", 91)
                    .bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                    .on_click(move |_, window, cx| click(&(), window, cx))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| start(&(), window, cx));
                actions = actions.child(self.begin_focus.track_section(button));
            }
            panel = panel.child(actions);
        }
        let heading = status("matching-load-checks", "입력 확인 · 전체 주파수".to_owned())
            .flex().flex_col().gap_1().line_height(gpui::rems(1.05))
            .when_some(self.circuit_blocker(), |section, reason|
            {
                section.child(status("matching-load-blocked", reason).role(Role::Alert)
                    .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x865100)))
            })
            .role(Role::Group).aria_label("입력 확인 · 전체 주파수").focus(|style| style.bg(rgb(0xe7f1ff)));
        panel.child(self.input_controls.check.track_section(heading))
            .children(self.notice_element())
            .child(checks::requirements(Some((load, &self.coupling.input_report)), Some(plane)))
            .child(self.input_samples(load, cx))
    }
}
