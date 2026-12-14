//! @brief 일반 설계의 개정별 해석과 검증용 고정 사례의 종료 기록을 분리한다.

use super::{Context, Div, FocusTarget, Role, Value, Window, Workspace, control, div, label, rgb, rows,
    section_title};
use super::super::condition_navigation::action;
use crate::core_display;
use crate::workspace::{job_state_label, named_control};
use commands::Visit;
use gpui::prelude::*;
use selection::{Page, Selection, Source};
use tracewave_core::Project;
use uuid::Uuid;

mod commands;
pub(super) mod measurements;
mod selection;

/// @brief 저장 조건이 없는 독립 캠페인에도 저장 개정은 반드시 존재한다.
type Origin = (Uuid, Option<Uuid>);

/// @brief 조회 당시의 출처와 기록을 묶어 다른 조건이나 개정으로 넘어가지 않게 한다.
struct Evidence
{
    origin: Origin,
    selected: Option<Selection>,
    detail: Value,
    recording: String,
}

/// @brief 범위 선택과 실제 작업 열기, 검증용 기록 넘기기를 별도로 제공한다.
pub(in crate::workspace::solver_conditions) struct History
{
    visit: Visit,
    queries: [FocusTarget; 3],
    heading: FocusTarget,
    jump: FocusTarget,
    pages: [FocusTarget; 2],
    evidence: Option<Evidence>,
}

impl Evidence
{
    /// @brief 버튼을 누른 시점에만 원본을 읽는다. 실패한 조회에서는 이동할 작업도 지운다.
    fn read(project: &Project, origin: Origin, source: Source) -> Self
    {
        let result = source.read(project, origin.0).and_then(|selected|
        {
            project.desktop_job_detail(selected.job).map(|detail| (selected, detail))
                .map_err(|error| format!("작업 조회 오류 · {}", core_display::error(&error)))
        });
        match result
        {
            Ok((selected, detail)) =>
            {
                let recording = rows(&detail["events"]).last().map_or_else(|| "작업 이벤트 미기록".to_owned(),
                    |last| measurements::recordings(project, last, selected.revision));
                Self { origin, selected: Some(selected), detail, recording }
            }
            Err(recording) => Self { origin, selected: None, detail: Value::Null, recording },
        }
    }

    /// @brief 검증 작업은 같은 저장 개정에서도 사용자 기판의 실행으로 표시하지 않는다.
    fn heading(&self) -> String
    {
        match &self.selected
        {
            Some(Selection { page: Some(page), .. }) =>
            {
                format!("RF 검증 · {} · {}번째 (총 {}건)", core_display::rf_stage(&page.source), page.position, page.count)
            }
            Some(entry) if entry.revision == self.origin.0 => "저장 개정의 설계 해석".to_owned(),
            Some(_) => "과거 입력 개정의 설계 해석".to_owned(),
            None => self.recording.clone(),
        }
    }

    /// @brief 종료값과 게시 여부를 먼저 읽고 캠페인과 원래 실행은 식별자로 추적한다.
    fn render(&self, history: &History, settings: Option<&Value>, cx: &mut Context<Workspace>) -> Div
    {
        let heading = self.heading();
        let title = div().id("solver-output-evidence").accessibility_id("solver-output-evidence")
            .role(Role::Group).aria_label(heading.clone()).py_1().px_2().border_1().border_color(rgb(0xd5deea))
            .bg(rgb(0xf4f7fb)).focus(|style| style.border_color(rgb(0x1464ce))).child(heading);
        let mut pane = div().flex().flex_col().gap_2().child(history.heading.track_section(title));
        let Some(selected) = &self.selected else
        {
            return pane;
        };
        let job = selected.job;
        let state = job_state_label(self.detail["state"].as_str());
        let mut revision = "이 작업의 입력 개정";
        if let Some(page) = &selected.page
        {
            revision = if selected.revision == self.origin.0
            {
                "검증 기준 · 저장 개정"
            }
            else
            {
                "검증 기준 · 과거 개정"
            };
            pane = pane.child(label("solver-output-rf-name", format!("고정 PEC 다이폴 · {}", page.source.name)))
                .child(label("solver-output-rf-scope", "사용자 기판과 별도로 실행한 검증 사례입니다.".to_owned())
                    .text_color(rgb(0x1157b3)));
        }
        else if let Some(settings) = settings
        {
            pane = pane.child(label("solver-output-selected-request", measurements::selected_request(settings))
                .text_color(rgb(0x304860)));
        }
        let recording = match self.detail["native_termination_error"].as_str()
        {
            Some(error) if self.recording == format!("게시 자료 조회 오류 · {error}") =>
            {
                "게시 자료 · 원본 확인 필요".to_owned()
            }
            _ => self.recording.clone(),
        };
        pane = pane.child(label("solver-output-actual-records", recording))
            .child(measurements::termination(&self.detail))
            .child(label("solver-output-actual-job", format!("조회 당시 {state} · 작업 {job}")))
            .child(label("solver-output-actual-revision", format!("{revision} {}", selected.revision)));
        let visit = history.visit;
        let target = match &selected.page
        {
            Some(page) => core_display::rf_stage(&page.source),
            None if selected.revision == self.origin.0 => "저장 개정".to_owned(),
            None => "과거 개정".to_owned(),
        };
        let open = named_control("solver-output-evidence-open", format!("{target} 작업 상세 열기"), 53);
        let mut bar = div().flex().flex_wrap().gap_2().child(action(&history.jump, open, cx,
            move |view, window, cx| visit.open(job, view, window, cx)));
        if let Some(page) = &selected.page
        {
            bar = bar.children(history.navigation(page, cx));
        }
        pane.child(bar)
    }
}

impl History
{
    /// @brief 범위 선택 뒤에는 근거 제목과 실제 작업으로 차례로 이동한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            visit: Visit::default(),
            queries: std::array::from_fn(|i| FocusTarget::new(49 + i as isize, window, cx)),
            heading: FocusTarget::new(52, window, cx),
            jump: FocusTarget::new(53, window, cx),
            pages: std::array::from_fn(|i| FocusTarget::new(54 + i as isize, window, cx)),
            evidence: None,
        }
    }

    /// @brief 긴 식별자는 속성에서 읽되 중앙의 검증 격자와 계산 단계를 함께 표시한다.
    pub(in crate::workspace::solver_conditions) fn properties(&self, origin: Origin) -> Option<Div>
    {
        let evidence = self.evidence.as_ref().filter(|record| record.origin == origin)?;
        let source = &evidence.selected.as_ref()?.page.as_ref()?.source;
        Some(div().min_w_0().flex().flex_col().gap_2().p_3()
            .child(section_title("RF 검증 원본").text_sm().font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label("solver-output-rf-stage", core_display::rf_stage(source)).text_color(rgb(0x1157b3)))
            .child(label("solver-output-rf-campaign", format!("캠페인 {}", source.campaign)))
            .child(label("solver-output-rf-run", format!("실행 {}", source.run))))
    }

    /// @brief 검증 사례의 처음과 끝에서는 실제로 열 수 있는 방향만 표시한다.
    fn navigation(&self, page: &Page, cx: &mut Context<Workspace>) -> Vec<Div>
    {
        let visit = self.visit;
        let commands = [
            ("solver-output-rf-previous", "이전 검증 기록", page.previous),
            ("solver-output-rf-next", "다음 검증 기록", page.next),
        ];
        commands.into_iter().enumerate().filter_map(|(index, (id, title, job))|
        {
            let source = Source::Rf(Some(job?));
            Some(action(&self.pages[index], control(id, title, 54 + index as isize), cx,
                move |view, window, cx| visit.query(source, view, window, cx)))
        }).collect()
    }

    /// @brief 범위와 선택한 저장 조건의 관계를 밝히고 다른 조건의 조회 결과를 숨긴다.
    pub(in crate::workspace::solver_conditions) fn render(
        &self, origin: Origin, settings: Option<&Value>, cx: &mut Context<Workspace>,
    ) -> gpui::Stateful<Div>
    {
        let visit = self.visit;
        let commands = [
            ("solver-output-history-saved", "저장 개정의 최근 해석", Source::Saved),
            ("solver-output-history-past", "과거 개정의 완료 해석", Source::Earlier),
            ("solver-output-history-rf", "RF 검증 기록", Source::Rf(None)),
        ];
        let actions = commands.into_iter().enumerate().map(|(index, (id, title, source))|
        {
            action(&self.queries[index], control(id, title, 49 + index as isize), cx,
                move |view, window, cx| visit.query(source, view, window, cx))
        });
        div().id(visit.id()).flex().flex_col().gap_2().pt_2()
            .child(section_title("실제 해석 기록"))
            .child(label("solver-output-history-scope",
                "설계 해석은 입력 개정별로 조회합니다. RF 검증은 모든 개정에 등록한 캠페인의 실행을 최신순으로 봅니다.".to_owned()))
            .child(div().flex().flex_wrap().gap_2().children(actions))
            .when_some(self.evidence.as_ref().filter(|record| record.origin == origin), |pane, record|
            {
                pane.child(record.render(self, settings, cx))
            })
    }
}
