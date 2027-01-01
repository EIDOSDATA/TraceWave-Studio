//! @brief 기술 도면의 원본·옵션·종이와 보존된 SVG·STEP 기록을 공용 프로젝트에서 조회한다.

mod annotation_form;
mod detail_area;
mod drawing;
mod drawing_title;
mod guard;
mod records;
mod viewport;
mod visit;
mod workbench;
#[cfg(test)]
mod tests;
mod handoff;
mod paper;
mod step;
mod pcb;
mod work;

use guard::drawing_change;
use crate::note::Note;
use crate::workspace::{Workspace, FocusTarget, control, label, scroll_focus_if, section_title};
use gpui::{
    AccessibleAction, App, ClickEvent, Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle,
    SharedString, Stateful, Subscription, Window, div, prelude::*, px, rgb,
};
use serde_json::{Value, json};
use std::rc::Rc;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

const DRAWING_FORMATS: [(&str, &str, &str); 3] = [("paper-svg","svg","SVG"),("paper-pdf","pdf","PDF"),("paper-dxf","dxf","DXF")];
const SHEETS: [(&str, &str); 2] = [("paper-a4","A4"),("paper-a3","A3")];
const ORIENTATIONS: [(&str, &str, &str); 2] = [("paper-landscape","landscape","가로"),("paper-portrait","portrait","세로")];

#[derive(Clone, Copy, PartialEq)]
enum Mode
{
    Drawing,
    Step,
    Pcb,
    Handoff,
}

/// @brief 출력 검토의 봉인 원본과 편집 조건, 표시 배율과 게시 영수증을 별도로 관리한다.
pub(crate) struct OutputView
{
    context: Value,
    history: Value,
    snapshot: Option<Value>,
    mode: Mode,
    options: Value,
    format: &'static str,
    scale: Entity<Note>,
    reviewed_scale: Option<String>,
    area: detail_area::Area,
    annotations: annotation_form::Form,
    handoff: handoff::HandoffView,
    pcb: pcb::State,
    preview: Value,
    visit: visit::Visit,
    viewport: viewport::Viewport,
    panels: workbench::Panels,
    order_focus: [FocusTarget; 8],
    review_focus: FocusTarget,
    close_focus: FocusTarget,
    evidence_focus: FocusTarget,
    page: usize,
    previous_page: FocusHandle,
    next_page: FocusHandle,
    paper_focus: FocusHandle,
    paper_anchor: ScrollAnchor,
    paper_area: ScrollHandle,
    _paper_scroll: [Subscription; 3],
    detail: Value,
    step: step::StepView,
    details_open: bool,
    error: Option<String>,
    snapshot_key: Option<(Uuid,Uuid)>,
    work: work::OutputWork,
}

impl OutputView
{
    /// @brief 현재 원본과 출력 이력을 처음 조회한다.
    pub(crate) fn open(project: &Project, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let previous_page = cx.focus_handle().tab_index(183).tab_stop(true);
        let next_page = cx.focus_handle().tab_index(184).tab_stop(true);
        let paper_focus = cx.focus_handle().tab_index(185).tab_stop(true);
        let paper_anchor = ScrollAnchor::for_handle(scroll.clone());
        let paper_scroll = [
            scroll_focus_if(&previous_page, &paper_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&next_page, &paper_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&paper_focus, &paper_anchor, Window::last_input_was_keyboard, window, cx),
        ];
        let scale = cx.new(|cx| Note::new("output-scale","도면 축척",cx).with_value("1".to_owned()).with_tab_index(117));
        cx.observe(&scale, |workspace,note,cx|
        {
            let changed = workspace.edit_output(|view,_|
            {
                if view.mode == Mode::Drawing && view.reviewed_scale.as_deref()
                    .is_some_and(|reviewed| note.read(cx).committed_value() != Some(reviewed))
                {
                    view.invalidate();
                    return true;
                }
                false
            }).unwrap_or(false);
            if changed
            {
                cx.notify();
            }
        }).detach();
        let mut view = Self
        {
            context:Value::Null,history:Value::Null,snapshot:None,mode:Mode::Drawing,
            options:Value::Null,format:"svg",scale,reviewed_scale:None,area:detail_area::Area::new(cx),
            annotations:annotation_form::Form::new(window, cx),preview:Value::Null,page:0,
            visit: visit::Visit::default(),
            viewport: viewport::Viewport::default(),
            panels: workbench::Panels::new(window, cx),
            order_focus: std::array::from_fn(|index| FocusTarget::new(260 + index as isize, window, cx)),
            review_focus: FocusTarget::new(180, window, cx),
            close_focus: FocusTarget::new(181, window, cx),
            evidence_focus: FocusTarget::new(182, window, cx),
            handoff: handoff::HandoffView::new(scroll, window, cx),
            pcb: pcb::State::new(window, cx),
            previous_page,next_page,paper_focus,paper_anchor,paper_area:scroll.clone(),_paper_scroll:paper_scroll,
            step: step::StepView::new(scroll, window, cx),
            detail:Value::Null,details_open:false,error:None,snapshot_key:None,work:work::OutputWork::new(window, cx),
        };
        view.refresh(project);
        view.options = view.context["default_options"].clone();
        view.load_annotations(project.head(),cx);
        if let Err(error) = view.select_work_format(project,view.work.format().unwrap_or("svg"))
        {
            view.error = Some(error.to_string());
        }
        view
    }

    /// @brief 작업 목록이 선택한 발행 또는 재검수의 원본 형식과 상세를 표시한다.
    pub(crate) fn open_job_record(&mut self, project: &Project, id: Uuid, cx: &App) -> Result<()>
    {
        let format = project.desktop_output_record_format(id)?;
        if self.format != format
        {
            self.require_pin_decision(cx)?;
        }
        let detail = project.export_get(id)?;
        self.select_work_format(project, format)?;
        self.detail = detail;
        self.details_open = true;
        self.error = None;
        Ok(())
    }

    /// @brief 설계 개정이 바뀌어도 명시적으로 선택한 기존 스냅샷을 유지한다.
    pub(crate) fn refresh(&mut self, project: &Project)
    {
        self.error = None;
        if let Err(error) = self.read_context(project,offset(&self.context,"snapshot_offset"))
        {
            self.error = Some(error.to_string());
        }
        else if let Err(error) = self.read_history(project,offset(&self.history,"offset"))
        {
            self.error = Some(error.to_string());
        }
        if let Err(error) = self.work.refresh(project)
        {
            self.error = Some(error.to_string());
        }
    }

    /// @brief 현재 또는 선택한 봉인본의 문맥과 허용된 출력 뷰를 조회한다.
    fn read_context(&mut self, project: &Project, start: usize) -> Result<()>
    {
        let mut input = json!({"snapshot_offset":start});
        if let Some(source) = &self.snapshot
        {
            input["snapshot"] = json!({"snapshot_id":source["snapshot_id"],"content_hash":source["content_hash"]});
        }
        self.context = project.export_context(&input,self.work.has_worker())?;
        Ok(())
    }

    /// @brief 현재 형식과 범위에 속한 출력 이력만 조회한다.
    fn read_history(&mut self, project: &Project, start: usize) -> Result<()>
    {
        match self.mode
        {
            Mode::Drawing | Mode::Step =>
            {
                let format = if self.mode == Mode::Drawing {self.format} else {"step"};
                self.history = project.export_list(&json!({"offset":start,"format":format}))?;
            }
            Mode::Pcb => self.history = project.export_list(&json!({"offset":start,"format":self.pcb.format()}))?,
            Mode::Handoff => self.handoff.refresh(project),
        }
        Ok(())
    }

    /// @brief 탭 변경 시 이전 형식의 검토 자료를 분리한다.
    fn select_mode(&mut self, project: &Project, mode: Mode) -> Result<()>
    {
        if self.mode != mode
        {
            self.mode = mode;
            self.detail = Value::Null;
            self.details_open = false;
            self.invalidate();
            self.read_history(project,0)?;
            if mode == Mode::Handoff
            {
                self.refresh_handoff_evidence(project,0)?;
            }
        }
        Ok(())
    }

    /// @brief 열어 둔 작업의 원래 형식으로 돌아간다.
    fn select_work_format(&mut self, project: &Project, format: &'static str) -> Result<()>
    {
        if format == "step"
        {
            return self.select_mode(project,Mode::Step);
        }
        let prior_pcb_format = self.pcb.format();
        if self.pcb.set_work_format(format)
        {
            if self.pcb.format() != prior_pcb_format
            {
                self.invalidate();
            }
            self.select_mode(project,Mode::Pcb)?;
            return self.read_history(project,0);
        }
        if self.format != format
        {
            self.format = format;
            self.details_open = false;
            self.detail = Value::Null;
            self.invalidate();
            if self.mode == Mode::Drawing
            {
                return self.read_history(project,0);
            }
        }
        self.select_mode(project,Mode::Drawing)
    }

    /// @brief 새 봉인 원본으로 교체할 때만 뷰와 치수 선택을 초기화한다.
    fn pick_snapshot(&mut self, project: &Project, snapshot: Value, start: usize) -> Result<()>
    {
        self.handoff.allow_source_change()?;
        let prior = self.snapshot.replace(snapshot);
        let source_changed = !prior.as_ref().zip(self.snapshot.as_ref()).is_some_and(|(old, new)| same_snapshot(old, new));
        if let Err(error) = self.read_context(project,start)
        {
            self.snapshot = prior;
            return Err(error);
        }
        if !source_changed
        {
            return Ok(());
        }
        self.options["views"] = self.context["default_options"]["views"].clone();
        self.include_annotation_view();
        self.area.reset_selection();
        self.annotations.reset_selection();
        self.handoff.snapshot_changed();
        self.pcb.snapshot_changed();
        self.detail = Value::Null;
        self.details_open = false;
        self.invalidate();
        if self.mode == Mode::Handoff
        {
            self.refresh_handoff_evidence(project,0)?;
        }
        Ok(())
    }

    /// @brief 저장 개정을 한 번 고정하고 돌려받은 원본을 연다.
    fn freeze(&mut self, project: &mut Project) -> Result<()>
    {
        self.handoff.allow_source_change()?;
        let revision = project.saved_revision();
        let pair = self.snapshot_key.filter(|(saved,_)| *saved == revision).unwrap_or_else(|| (revision,Uuid::new_v4()));
        self.snapshot_key = Some(pair);
        let snapshot = project.seal_output_revision(pair.0,pair.1)?;
        self.pick_snapshot(project,snapshot,0)?;
        self.snapshot_key = None;
        Ok(())
    }

    /// @brief 출력 조건이 바뀌면 검토 캐시와 종이 표시 위치만 비운다.
    fn invalidate(&mut self)
    {
        self.reset_position();
        self.step.clear();
        self.preview = Value::Null;
        self.visit = visit::Visit::default();
        self.reviewed_scale = None;
        self.page = 0;
        self.viewport = viewport::Viewport::default();
    }

    /// @brief 원본은 그대로 두고 출력 목록의 뷰를 넣거나 뺀다.
    fn update_view(&mut self, view: &Value) -> Result<()>
    {
        let choices = self.options["views"].as_array_mut().ok_or(Error::Schema("선택한 도면 뷰의 목록이 없습니다."))?;
        if let Some(index) = choices.iter().position(|chosen| chosen == view)
        {
            if choices.len() == 1
            {
                return Err(Error::Schema("기판 외형 또는 층 뷰를 하나 이상 선택하십시오."));
            }
            choices.remove(index);
        }
        else
        {
            if choices.len() >= 8
            {
                return Err(Error::Resource("한 기술 도면에 뷰를 8개까지 선택할 수 있습니다."));
            }
            choices.push(view.clone());
        }
        self.invalidate();
        Ok(())
    }

    /// @brief 검토는 현재 선택한 형식의 코어 미리보기만 요청한다.
    fn review(&mut self, project: &Project, cx: &App) -> Result<()>
    {
        self.require_pin_decision(cx)?;
        self.invalidate();
        self.detail = Value::Null;
        self.details_open = false;
        let source = self.snapshot.as_ref().ok_or(Error::Schema("출력에 사용할 봉인 원본을 먼저 선택하십시오."))?;
        self.preview = match self.mode
        {
            Mode::Drawing =>
            {
                let number = self.scale_number(cx)?;
                self.options["scale"] = json!(number);
                let mut options = self.options.clone();
                if let Some(recipe) = self.annotations.build_recipe(&options)?
                {
                    options["annotations"] = recipe;
                }
                let preview = project.preview_output_drawing(source,self.format,&options)?;
                self.reviewed_scale = self.scale.read(cx).committed_value().map(str::to_owned);
                preview
            }
            Mode::Step => project.preview_output_step(source,self.work.has_worker())?,
            Mode::Pcb => self.pcb.review(project,source,&self.context)?,
            Mode::Handoff => return Err(Error::Unsupported("보고서 및 인계 검토를 사용하십시오.")),
        };
        Ok(())
    }

    /// @brief 조합이 끝난 유한한 출력 축척을 읽는다.
    fn scale_number(&self, cx: &App) -> Result<f64>
    {
        let scale = self.scale.read(cx).committed_value().ok_or(Error::Schema("조합 중인 축척을 먼저 확정하십시오."))?;
        scale.trim().parse::<f64>().ok().filter(|number| (0.01..=100.0).contains(number))
            .ok_or(Error::Schema("도면 축척은 0.01~100 사이의 숫자를 입력하십시오."))
    }

    /// @brief 검토와 같은 출력 축척일 때만 게시를 허용한다.
    fn has_review(&self, cx: &App) -> bool
    {
        !self.preview.is_null() && (self.mode != Mode::Drawing || self.scale.read(cx).committed_value() == self.reviewed_scale.as_deref())
    }

}

/// @brief 같은 이름의 다른 스냅샷이나 다른 봉인 해시에서 검토와 편집을 재사용하지 않는다.
fn same_snapshot(old: &Value, new: &Value) -> bool
{
    ["snapshot_id", "revision_id", "content_hash"].into_iter().all(|key|
    {
        old[key].as_str().is_some_and(|value| !value.is_empty()) && old[key] == new[key]
    })
}

/// @brief 키보드와 화면 읽기 프로그램의 실행에도 같은 검토와 초점 처리를 적용한다.
fn command(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    run: impl Fn(&mut OutputView, &mut Project, &mut App) -> Result<Option<FocusHandle>> + 'static,
) -> Stateful<Div>
{
    command_with_action(button, None, cx, run)
}

/// @brief 펼치기와 접기 같은 접근성 동작도 현재 단추의 검토와 초점 처리를 거친다.
fn command_with_action(
    button: Stateful<Div>, action: Option<AccessibleAction>, cx: &mut Context<Workspace>,
    run: impl Fn(&mut OutputView, &mut Project, &mut App) -> Result<Option<FocusHandle>> + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        let focus = workspace.edit_output(|view, project|
        {
            match run(view, project, cx)
            {
                Ok(focus) =>
                {
                    view.error = None;
                    focus
                }
                Err(error) =>
                {
                    view.error = Some(error.to_string());
                    None
                }
            }
        }).flatten();
        if let Some(focus) = focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }));
    let click = activate.clone();
    let button = if let Some(action) = action
    {
        let specific = activate.clone();
        button.on_a11y_action(action, move |_, window, cx| specific(&(), window, cx))
    }
    else
    {
        button
    };
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

/// @brief 공용 출력 조작의 오류를 작업대에 남긴다.
fn action(cx: &mut Context<Workspace>, run: impl Fn(&mut OutputView,&mut Project,&mut App) -> Result<()> + 'static)
    -> impl Fn(&ClickEvent,&mut Window,&mut App) + 'static
{
    cx.listener(move |workspace,_,_,cx|
    {
        workspace.edit_output(|view,project|
        {
            view.error = run(view,project,cx).err().map(|error| error.to_string());
        });
        cx.notify();
    })
}

fn panel() -> Div
{
    div().flex().flex_col().gap_2().p_2().rounded(px(5.)).border_1().border_color(rgb(0xd3dce5)).bg(rgb(0xffffff))
}

fn tab(id: &'static str, name: &'static str, index: isize, selected: bool) -> Stateful<Div>
{
    control(id,name,index).when(selected, |button| button.aria_label(format!("{name} · 선택됨")).bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)))
}

fn choice(id: String, text: String, selected: bool, index: isize) -> Stateful<Div>
{
    let id = SharedString::from(id);
    div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(text.clone())
        .tab_index(index).px_2().py_1().text_sm().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
        .focus(|style| style.border_color(rgb(0x125ca5))).hover(|style| style.bg(rgb(0xdceaf8)))
        .when(selected, |button| button.aria_label(format!("{text} · 선택됨")).bg(rgb(0xe5eefc))
            .border_color(rgb(0x1464ce))).cursor_pointer().child(text)
}

fn alert(id: impl Into<SharedString>, message: String) -> Stateful<Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).text_sm().child(message)
}

fn omissions(value: &Value) -> Div
{
    let rows = rows(value);
    div().flex().flex_col().gap_1().when(!rows.is_empty(),|view| view
        .child(label("output-omissions-count",format!("출력 제외 {}개",rows.len())))
        .children(rows.iter().enumerate().map(|(index,row)|
        {
            let name = row["label"].as_str().unwrap_or("이름 미기록");
            let reason = row["reason_label"].as_str().or_else(|| row["reason"].as_str()).unwrap_or("사유 미기록");
            let reason = if reason == "include_in_export=false" {"출력 제외로 설정"} else {reason};
            label(format!("output-omission-{index}"),format!("{name} · {reason}"))
        })))
}

fn state(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("queued") => "대기",
        Some("running") => "실행 중",
        Some("completed") => "완료",
        Some("cancel_requested") => "취소 요청",
        Some("cancelled") => "취소",
        Some("interrupted") => "중단",
        Some("failed") => "실패",
        _ => "미기록",
    }
}

fn date(value: &Value) -> String
{
    value.as_i64().and_then(Project::output_timestamp).unwrap_or_else(|| "시각 미기록".to_owned())
}

fn offset(value: &Value, key: &str) -> usize
{
    value[key].as_u64().unwrap_or(0) as usize
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
