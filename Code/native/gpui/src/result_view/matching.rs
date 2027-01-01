//! @brief 외부 이상 RLC 정의의 원래 값과 독립적인 검토·저장 흐름을 표시한다.

mod definition;
mod coupling;
mod schematic;
#[cfg(test)]
mod tests;

use gpui::{App, Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;

use super::{array, source_button, status, table_with_spans, workbench::command};
use crate::workspace::{FocusTarget, Workspace, control, section_title};
use definition::Draft;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page
{
    #[default]
    Setup,
    Load,
    Result,
}

pub(super) struct MatchingView
{
    viewport: gpui::ScrollHandle,
    library: Value,
    selected: Value,
    draft: Option<Draft>,
    coupling: coupling::View,
    page: Page,
    notice: Option<(String, bool)>,
    new_focus: FocusTarget,
    copy_focus: FocusTarget,
    setup_focus: FocusTarget,
    load_focus: FocusTarget,
    load_page_focus: FocusTarget,
    input_controls: coupling::selection::Controls,
    begin_focus: FocusTarget,
    result_focus: FocusTarget,
    outcome_focus: coupling::results::Anchors,
}

impl MatchingView
{
    pub(super) fn new(scroll: &gpui::ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            viewport: scroll.clone(),
            library: Value::Null,
            selected: Value::Null,
            draft: None,
            coupling: coupling::View::default(),
            page: Page::Setup,
            notice: None,
            new_focus: FocusTarget::new(40, window, cx),
            copy_focus: FocusTarget::new(41, window, cx),
            setup_focus: FocusTarget::new(42, window, cx),
            load_focus: FocusTarget::new(43, window, cx),
            result_focus: FocusTarget::new(44, window, cx),
            outcome_focus: coupling::results::Anchors::new(window, cx),
            load_page_focus: FocusTarget::new(85, window, cx),
            input_controls: coupling::selection::Controls::new(window, cx),
            begin_focus: FocusTarget::new(91, window, cx),
        }
    }

    /// @brief 회로 정의와 고정 입력·저장 결과는 양쪽 패널에서 읽고 결합 계산 초안은 원래 편집기를 사용한다.
    pub(super) fn docked(&self) -> bool
    {
        self.page == Page::Setup || (self.draft.is_none() && (self.page == Page::Load
            || (self.page == Page::Result && !self.coupling.has_draft())))
    }

    /// @brief 같은 개정에서 읽은 원래 부하와 결합 결과를 구별한다.
    pub(super) fn properties(&self) -> Div
    {
        match self.page
        {
            Page::Result => self.result_properties(),
            Page::Load => self.load_properties(),
            Page::Setup => self.setup_properties(),
        }
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some() || self.coupling.has_draft()
    }

    pub(super) fn entry_focus(&self, cx: &App) -> FocusHandle
    {
        self.draft.as_ref().map(|draft| draft.entry_focus(cx)).or_else(|| self.coupling.entry_focus(cx))
            .unwrap_or_else(|| self.page_focus())
    }

    /// @brief 작업대 진입 시 저장된 단계의 첫 명령으로 이동한다. 작성 중인 초안의 제목은 별도 복원한다.
    pub(super) fn page_focus(&self) -> FocusHandle
    {
        match self.page
        {
            Page::Setup => self.new_focus.handle(),
            Page::Load => self.load_focus.handle(),
            Page::Result => self.result_focus.handle(),
        }
    }

    /// @brief 상위 결과 탭이나 명령에서 돌아올 때도 열려 있던 자료를 다시 확인한다.
    pub(super) fn reenter(&mut self, project: &Project)
    {
        self.coupling.renew_input();
        self.open(project);
        if self.has_draft()
        {
            return;
        }
        match self.page
        {
            Page::Result =>
            {
                self.reopen_outcome(project);
            }
            Page::Load if self.coupling.has_load() =>
            {
                if let Err(error) = self.recheck_load(project)
                {
                    self.rejected_load(error);
                }
            }
            _ => (),
        }
    }

    fn open(&mut self, project: &Project)
    {
        match project.network_library(project.head())
        {
            Ok(library) =>
            {
                self.coupling.follow_library(&library["revision_id"]);
                self.coupling.follow_result_revision(&library["revision_id"]);
                self.library = library;
                if self.selected().is_none()
                {
                    self.selected = Value::Null;
                }
            }
            Err(error) =>
            {
                self.coupling.clear_load();
                self.coupling.clear_result();
                self.library = Value::Null;
                self.notice = Some((error.to_string(), true));
            }
        }
    }

    fn selected(&self) -> Option<&Value>
    {
        array(&self.library["circuits"]).iter().find(|record| record["id"] == self.selected)
    }

    pub(super) fn render_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let circuits = array(&self.library["circuits"]);
        div().flex_none().flex().flex_col().min_w_0().gap_2()
            .when(self.docked(), |panel| panel.w_full().p_2())
            .when(!self.docked(), |panel| panel.w(px(275.)))
            .child(section_title("저장된 회로").text_sm())
            .when(circuits.is_empty(), |panel| {
                panel.child(status("matching-empty", "저장된 외부 회로 정의가 없습니다.".to_owned()))
            })
            .children(circuits.iter().enumerate().map(|(index, record)| {
                let selected = record["id"] == self.selected;
                let id = record["id"].clone();
                let entry = format!("matching-circuit-{index}");
                let name = show(&record["name"]).to_owned();
                if self.has_draft()
                {
                    return status(entry, name);
                }
                let button = command(source_button(entry, name, index, selected), cx, move |view, _|
                {
                    if view.matching.selected != id
                    {
                        view.matching.coupling.renew_input();
                        view.matching.selected = id.clone();
                        view.matching.coupling.clear_result();
                    }
                    view.matching.notice = None;
                    view.matching.review_target()
                });
                if self.docked()
                {
                    self.input_controls.circuit(index, button)
                }
                else
                {
                    button
                }
            }))
    }

    /// @brief 입력 대조와 결합 복구는 해당 초점 바로 아래에 같은 오류를 한 번만 표시한다.
    fn notice_element(&self) -> Option<gpui::Stateful<Div>>
    {
        let (message, failed) = self.notice.as_ref()?;
        Some(div().id("matching-notice").accessibility_id("matching-notice")
            .role(if *failed { Role::Alert } else { Role::Status })
            .aria_label(message.clone()).child(message.clone())
            .when(*failed, |item| item.text_color(rgb(0x91251e))))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2();
        if let Some(draft) = &self.draft
        {
            return panel.children(self.notice_element()).child(draft.render(cx));
        }
        if self.page == Page::Setup || (self.page == Page::Result && !self.coupling.has_draft())
        {
            panel = panel.children(self.notice_element());
        }
        else
        {
            panel = panel.gap_1();
        }
        let tabs = [
            ("matching-page-setup", "회로 구성", Page::Setup, &self.setup_focus),
            ("matching-page-load", "입력 데이터", Page::Load, &self.load_focus),
            ("matching-page-result", "결합 결과", Page::Result, &self.result_focus),
        ];
        panel = panel.child(div().id("matching-tabs").accessibility_id("matching-tabs")
            .role(Role::Group).aria_label("외부 정합망 단계").flex().flex_wrap().gap_1().bg(rgb(0xf4f7fb)).p_1()
            .children(tabs.into_iter().enumerate().map(|(index, (id, label, page, focus))|
        {
            let tab = control(id, label, 42 + index as isize).aria_selected(self.page == page)
                .rounded(px(0.)).border_0().border_b_2().border_color(rgb(0xf4f7fb))
                .when(self.page == page, |button| button.bg(rgb(0xffffff)).border_color(rgb(0x1464ce)))
                .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x20344c)));
            let tab = command(tab, cx, move |view, project|
            {
                if view.matching.page != page
                {
                    view.matching.coupling.renew_input();
                    view.matching.page = page;
                }
                if page == Page::Result && !view.matching.has_draft()
                {
                    return view.matching.reopen_outcome(project);
                }
                if page == Page::Load
                {
                    // 결과 오류가 탭 위에서 입력 확인 영역으로 옮겨지면 탭의 위치도 달라진다.
                    view.matching.load_focus.reveal_after_layout(&view.matching.viewport);
                    return Some(view.matching.load_focus.handle());
                }
                None
            });
            if page == Page::Load || (page == Page::Result && self.coupling.has_draft())
            {
                focus.track_section(tab)
            }
            else
            {
                focus.track(tab)
            }
        })).when(self.page == Page::Load && self.coupling.has_draft(), |tabs|
        {
            // 아래쪽 탭으로 돌아온 직후에도 결합 초안으로 복귀하는 단추가 가려지지 않도록 한다.
            tabs.child(div().id(format!("matching-resume-{}", self.coupling.input_request())).child(self.load_picker(cx)))
        }));
        match self.page
        {
            Page::Load => return panel.child(self.render_load(cx)),
            Page::Result => return panel.child(self.render_outcomes(cx)),
            Page::Setup => (),
        }
        let selected = self.selected();
        let request = self.coupling.input_request();
        panel.child(div().id(format!("matching-start-{request}")).flex().flex_wrap().gap_2()
            .when(!self.has_draft(), |toolbar| toolbar.child(self.new_focus.track(control("matching-new", "새 회로", 40)
                .on_click(cx.listener(move |workspace, _, window, cx| definition::begin(workspace, request, false, window, cx))))))
            .when(selected.is_some() && !self.has_draft(), |toolbar| toolbar.child(
                self.copy_focus.track_section(control("matching-copy", "선택 회로에서 새 정의", 41)
                    .on_click(cx.listener(move |workspace, _, window, cx| definition::begin(workspace, request, true, window, cx)))),
            )))
            .when(selected.is_none(), |panel|
            {
                panel.child(status("matching-setup-empty",
                    "저장된 회로를 선택하거나 새 회로를 작성하십시오. 입력에서 안테나 방향으로 연결을 표시합니다.".into())
                    .p_2().bg(rgb(0xf4f7fb)))
            })
            .when_some(selected, |panel, record|
            {
                panel.child(status("matching-record-name", show(&record["name"]).to_owned()))
                    .when_some(self.circuit_blocker(), |panel, message|
                    {
                        panel.child(status("matching-setup-blocked", message).p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x865100)))
                    })
                    .child(summary(&record["display"]))
                    .child(status("matching-record-origin", format!("작성 기준 개정 {}", show(&record["created_revision"]))))
            })
    }
}

fn summary(display: &Value) -> Div
{
    let elements = array(&display["elements"]);
    let diagram = schematic::diagram(elements, "matching-ladder");
    let mut table = Vec::with_capacity(elements.len());
    for (index, element) in elements.iter().enumerate()
    {
        let name = show(&element["name"]);
        let connection = connection_name(show(&element["connection"]));
        let kind = show(&element["kind"]);
        let value = element["value_text"].as_str().filter(|entry| !entry.is_empty())
            .map_or_else(|| "미정".to_owned(), |entry| format!("{entry} {}", show(&element["value_unit"])));
        let state = state_name(show(&element["state"]));
        table.push((format!("matching-summary-{index}"),vec![name.to_owned(),connection.to_owned(),
            kind.to_owned(),value,state.to_owned(),quantity_state(&element["value"]["status"]).to_owned()]));
    }
    let input = show(&display["input_reference_plane"]);
    let load = show(&display["load_reference_plane"]);
    div().flex().flex_col().gap_2().child(diagram)
        .child(status("matching-planes", format!("입력 기준면 {input} · 부하 기준면 {load}")))
        .child(table_with_spans("matching-elements", "외부 회로 소자의 원래 값",
            &["이름", "연결", "종류", "값", "상태", "수량 원본"], &[2,2,1,3,2,2],table))
        .children(array(&display["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(index, reference)| {
            status(format!("matching-source-{index}"), format!("회로 출처 {reference}"))
        }))
}

fn show(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.is_empty()).unwrap_or("미정")
}

fn connection_name(connection: &str) -> &str
{
    match connection
    {
        "series" => "직렬",
        "shunt" => "병렬",
        other => other,
    }
}

fn state_name(state: &str) -> &str
{
    match state
    {
        "connected" => "연결",
        "open" => "개방",
        "short" => "단락",
        "dnp" => "미실장",
        other => other,
    }
}

fn quantity_state(state: &Value) -> &str
{
    match state.as_str()
    {
        Some("user_entered") => "직접 입력",
        Some("source_default") => "출처 기준값",
        Some("estimated") => "추정값",
        _ => "미정",
    }
}
