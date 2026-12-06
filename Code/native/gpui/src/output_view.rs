//! @brief 기술 도면의 원본·옵션·종이와 보존된 SVG·STEP 기록을 공용 프로젝트에서 조회한다.

mod annotation_form;
mod detail_area;
mod handoff;
mod paper;
mod pcb;
mod work;

use crate::note::Note;
use crate::workspace::{Workspace, control, label, scroll_focus_if, section_title};
use gpui::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle,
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
    page: usize,
    previous_page: FocusHandle,
    next_page: FocusHandle,
    paper_focus: FocusHandle,
    paper_anchor: ScrollAnchor,
    _paper_scroll: [Subscription; 3],
    detail: Value,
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
        cx.observe(&scale, |workspace,note,cx| {
            let changed = workspace.edit_output(|view,_| {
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
        let mut view = Self {context:Value::Null,history:Value::Null,snapshot:None,mode:Mode::Drawing,
            options:Value::Null,format:"svg",scale,reviewed_scale:None,area:detail_area::Area::new(cx),
            annotations:annotation_form::Form::new(cx),preview:Value::Null,page:0,
            handoff:handoff::HandoffView::new(scroll,window,cx),pcb:pcb::State::new(),
            previous_page,next_page,paper_focus,paper_anchor,_paper_scroll:paper_scroll,
            detail:Value::Null,details_open:false,error:None,snapshot_key:None,work:work::OutputWork::new()};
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
    pub(crate) fn open_job_record(&mut self, project: &Project, id: Uuid) -> Result<()>
    {
        let format = project.desktop_output_record_format(id)?;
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
            self.detail = Value::Null;
            self.invalidate();
            if self.mode == Mode::Drawing
            {
                return self.read_history(project,0);
            }
        }
        self.select_mode(project,Mode::Drawing)
    }

    fn pick_snapshot(&mut self, project: &Project, snapshot: Value, start: usize) -> Result<()>
    {
        let prior = self.snapshot.replace(snapshot);
        let source_changed = prior.as_ref().map(|value| &value["snapshot_id"]) != self.snapshot.as_ref().map(|value| &value["snapshot_id"]);
        if let Err(error) = self.read_context(project,start)
        {
            self.snapshot = prior;
            return Err(error);
        }
        self.options["views"] = self.context["default_options"]["views"].clone();
        self.include_annotation_view();
        self.area.reset_selection();
        self.annotations.reset_selection();
        if source_changed
        {
            self.handoff.snapshot_changed();
            self.pcb.snapshot_changed();
        }
        self.detail = Value::Null;
        self.details_open = false;
        self.invalidate();
        if self.mode == Mode::Handoff
        {
            self.refresh_handoff_evidence(project,0)?;
        }
        Ok(())
    }

    fn freeze(&mut self, project: &mut Project) -> Result<()>
    {
        let revision = project.saved_revision();
        let pair = self.snapshot_key.filter(|(saved,_)| *saved == revision).unwrap_or_else(|| (revision,Uuid::new_v4()));
        self.snapshot_key = Some(pair);
        let snapshot = project.seal_output_revision(pair.0,pair.1)?;
        self.pick_snapshot(project,snapshot,0)?;
        self.snapshot_key = None;
        Ok(())
    }

    fn invalidate(&mut self)
    {
        self.preview = Value::Null;
        self.reviewed_scale = None;
        self.page = 0;
    }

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

    fn review(&mut self, project: &Project, cx: &App) -> Result<()>
    {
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

    fn scale_number(&self, cx: &App) -> Result<f64>
    {
        let scale = self.scale.read(cx).committed_value().ok_or(Error::Schema("조합 중인 축척을 먼저 확정하십시오."))?;
        scale.trim().parse::<f64>().ok().filter(|number| (0.01..=100.0).contains(number))
            .ok_or(Error::Schema("도면 축척은 0.01~100 사이의 숫자를 입력하십시오."))
    }

    fn has_review(&self, cx: &App) -> bool
    {
        !self.preview.is_null() && (self.mode != Mode::Drawing || self.scale.read(cx).committed_value() == self.reviewed_scale.as_deref())
    }

    /// @brief 코어와 별도 기록자를 열지 않고 본창의 현재 프로젝트에서 조회한다.
    pub(crate) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().w_full().flex().flex_col().gap_3().id("output-workspace")
            .child(div().flex().flex_wrap().gap_2()
                .child(tab("output-drawing","기술 도면",24,self.mode == Mode::Drawing)
                    .on_click(action(cx,|view,project,_| view.select_mode(project,Mode::Drawing))))
                .child(tab("output-step","STEP",25,self.mode == Mode::Step)
                    .on_click(action(cx,|view,project,_| view.select_mode(project,Mode::Step))))
                .child(tab("output-pcb","PCB / CAM",26,self.mode == Mode::Pcb)
                    .on_click(action(cx,|view,project,_| view.select_mode(project,Mode::Pcb))))
                .child(tab("output-handoff","보고서 및 인계",27,self.mode == Mode::Handoff)
                    .on_click(action(cx,|view,project,_| view.select_mode(project,Mode::Handoff)))))
            .when_some(self.work_status(cx),|view,status| view.child(status))
            .when_some(self.error.clone(), |view,error| view.child(alert("output-error",error)))
            .when(self.mode != Mode::Handoff,|view| view.child(div().w_full().flex().gap_3().items_start()
                .child(panel().w(px(213.)).flex_shrink_0().child(self.sources(project,cx)).child(self.records(cx)))
                .child(div().flex_1().min_w_0().child(self.center(cx)))
                .child(panel().w(px(207.)).flex_shrink_0().child(self.options(cx)))))
            .when(self.mode == Mode::Handoff,|view| view.child(self.render_handoff(project,cx)))
    }

    fn sources(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        let current = self.context["project_name"].as_str().unwrap_or("현재 프로젝트");
        let dirty = project.saved_revision() != project.head();
        let offset = offset(&self.context,"snapshot_offset");
        let line = |snapshot: &Value| {
            let title = snapshot["description"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("봉인 스냅샷");
            let since = date(&snapshot["sealed_at"]);
            format!("{title} · {since}")
        };
        let mut view = div().flex().flex_col().gap_2().child(section_title("출력 원본"))
            .child(label("output-current",format!("현재 편집 · {current}")))
            .when(dirty,|view| view.child(label("output-dirty","새 원본을 고정하려면 현재 편집 개정을 저장하십시오.".to_owned())))
            .when(!dirty,|view| view.child(control("output-seal","저장 개정 고정",28).on_click(action(cx,|view,project,_| view.freeze(project)))))
            .child(label("output-source-count",format!("봉인 원본 {}건",self.context["snapshot_total"].as_u64().unwrap_or(0))));
        for (index,snapshot) in rows(&self.context["snapshots"]).iter().enumerate()
        {
            let selected = self.snapshot.as_ref().is_some_and(|row| row["snapshot_id"] == snapshot["snapshot_id"]);
            let snapshot = snapshot.clone();
            view = view.child(choice(format!("output-snapshot-{index}"),line(&snapshot),selected,29+index as isize)
                .on_click(action(cx,move |view,project,_| view.pick_snapshot(project,snapshot.clone(),offset))));
        }
        view.child(div().flex().gap_2()
            .when(offset > 0,|line| line.child(control("output-snapshot-back","이전 원본",54)
                .on_click(action(cx,move |view,project,_| view.read_context(project,offset.saturating_sub(25))))))
            .when_some(self.context["snapshot_next_offset"].as_u64(),|line,next| line.child(control("output-snapshot-more","다음 원본",55)
                .on_click(action(cx,move |view,project,_| view.read_context(project,next as usize))))))
    }

    fn records(&self, cx: &mut Context<Workspace>) -> Div
    {
        let start = offset(&self.history,"offset");
        let mut records = div().flex().flex_col().gap_2().border_t_1().border_color(rgb(0xd3dce5)).pt_2()
            .child(section_title("보존 출력"))
            .when(rows(&self.history["items"]).is_empty(), |view| view.child(label("output-no-records","보존 출력이 없습니다.".to_owned())));
        for (index,row) in rows(&self.history["items"]).iter().enumerate()
        {
            let id = row["job_id"].as_str().and_then(|value| Uuid::parse_str(value).ok());
            let Some(id) = id else
            {
                continue;
            };
            let name = self.record_title(row);
            let title = format!("{name} · {} · {}",state(&row["state"]),date(&row["created_at"]));
            records = records.child(choice(format!("output-record-{index}"),title,row["job_id"] == self.detail["job_id"],80+index as isize)
                .on_click(action(cx,move |view,project,_| {
                    view.detail = project.export_get(id)?;
                    view.details_open = false;
                    Ok(())
                })));
        }
        records.child(div().flex().gap_2()
            .when(start > 0,|line| line.child(control("output-record-back","이전 출력",106)
                .on_click(action(cx,move |view,project,_| view.read_history(project,start.saturating_sub(25))))))
            .when_some(self.history["next_offset"].as_u64(),|line,next| line.child(control("output-record-more","다음 출력",107)
                .on_click(action(cx,move |view,project,_| view.read_history(project,next as usize))))))
    }

    fn options(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut view = div().flex().flex_col().gap_2().child(section_title("출력 기준"))
            .child(label("output-physics","제작·실측 적합성 미확립".to_owned()));
        if let Some(snapshot) = &self.snapshot
        {
            let source = self.context["source_name"].as_str().unwrap_or("봉인 원본");
            let name = self.context["source_revision_label"].as_str().unwrap_or("보존된 출력 스냅샷");
            view = view.child(label("output-selected",format!("선택 원본 · {source} · {name}")))
                .when_some(snapshot["revision_id"].as_str(), |panel, revision| {
                    panel.child(label("output-selected-revision", format!("출력 입력 개정 {revision}")))
                });
        }
        if self.mode == Mode::Drawing
        {
            if self.format == "pdf" && self.has_review(cx)
                && let Some(name) = self.preview["font"]["postscript_name"].as_str()
            {
                view = view.child(label("output-pdf-font",format!("PDF 포함 글꼴 · {name}")));
            }
            view = view.child(div().flex().flex_wrap().gap_1().children(DRAWING_FORMATS.into_iter().enumerate().map(|(index,(id,format,title))| {
                tab(id,title,110+index as isize,self.format == format).on_click(action(cx,move |view,project,_| {
                    view.select_work_format(project,format)
                }))
            })));
            view = view.child(div().flex().flex_wrap().gap_1().children(SHEETS.into_iter().enumerate().map(|(index,(id,sheet))| {
                tab(id,sheet,113+index as isize,self.options["sheet"] == sheet).on_click(action(cx,move |view,_,_| {
                    view.options["sheet"] = json!(sheet);
                    view.invalidate();
                    Ok(())
                }))
            })));
            view = view.child(div().flex().flex_wrap().gap_1().children(ORIENTATIONS.into_iter().enumerate().map(|(index,(id,orientation,title))| {
                tab(id,title,115+index as isize,self.options["orientation"] == orientation).on_click(action(cx,move |view,_,_| {
                    view.options["orientation"] = json!(orientation);
                    view.invalidate();
                    Ok(())
                }))
            })));
            view = view.child(label("output-scale-label","축척 · 종이 대 모델".to_owned())).child(self.scale.clone());
            view = view.child(div().flex().flex_wrap().gap_1().children([
                ("output-dimensions","치수","dimensions"),("output-notes","주석","notes")].into_iter().enumerate().map(|(index,(id,title,key))| {
                tab(id,title,118+index as isize,self.options[key] == true).on_click(action(cx,move |view,_,_| {
                    view.options[key] = json!(view.options[key] != true);
                    view.invalidate();
                    Ok(())
                }))
            })));
            if self.snapshot.is_some()
            {
                view = view.child(label("output-views-label","도면 뷰".to_owned()));
                view = view.child(tab("output-detail-edit","상세 영역",120,self.area.is_open())
                    .on_click(action(cx,|view,_,_| {
                        view.detail = Value::Null;
                        view.details_open = false;
                        view.area.toggle(&view.options);
                        Ok(())
                    })));
                view = view.child(control("output-annotation-edit","참조 치수 설정",121).aria_expanded(self.annotations.is_open())
                    .on_click(action(cx,|view,_,_| {
                        view.detail = Value::Null;
                        view.details_open = false;
                        view.annotations.toggle();
                        Ok(())
                    })));
                let layers = std::iter::once(("기판 외형",json!({"kind":"outline"}))).chain(rows(&self.context["layers"]).iter()
                    .map(|row| (row["name"].as_str().unwrap_or("이름 미기록 층"),json!({"kind":"layer","layer_id":row["id"]}))))
                    .chain(std::iter::once(("적층 단면",json!({"kind":"stackup"}))));
                for (index,(name,kind)) in layers.enumerate()
                {
                    let chosen = rows(&self.options["views"]).contains(&kind);
                    view = view.child(choice(format!("output-view-{index}"),name.to_owned(),chosen,123+index as isize)
                        .on_click(action(cx,move |view,_,_| view.update_view(&kind))));
                }
            }
        }
        else if self.mode == Mode::Step
        {
            let status = if self.work.has_worker() {"OCCT 작업자 연결"} else {"OCCT 작업자 미연결 · 보존 기록 조회 가능"};
            view = view.child(label("output-cad-runtime",status.to_owned()))
                .child(label("output-step-basis","STEP AP242 · mm · 프로젝트 원점".to_owned()));
        }
        else if self.mode == Mode::Pcb
        {
            view = view.child(self.manufacturing_basis());
        }
        view
    }

    fn center(&self, cx: &mut Context<Workspace>) -> Div
    {
        if !self.detail.is_null()
        {
            return self.output_detail(cx);
        }
        if self.mode == Mode::Pcb
        {
            return self.manufacturing(cx);
        }
        let mut view = panel().child(div().flex().items_center().flex_wrap().gap_2().child(section_title("출력 검토"))
            .when(self.snapshot.is_some(),|line| line.child(control("output-review","출력 내용 검토",180)
                .on_click(action(cx,|view,project,cx| view.review(project,cx)))))
            .when_some(self.publish_button(cx),|line,button| line.child(button)));
        let views = rows(&self.options["views"]);
        if self.mode == Mode::Drawing && self.snapshot.is_some()
            && (self.area.is_open() || views.iter().any(|view| view["kind"] == "detail"))
        {
            view = view.child(self.area.render(rows(&self.context["layers"]),views,cx));
        }
        if self.mode == Mode::Drawing && self.snapshot.is_some() && self.annotations.is_open()
        {
            view = view.child(self.render_annotations(cx));
        }
        if !self.has_review(cx)
        {
            let message = if self.snapshot.is_some() {"출력 내용 검토를 실행하십시오."} else {"출력에 사용할 봉인 원본을 선택하십시오."};
            return view.child(label("output-review-required",message.to_owned()));
        }
        for (index,issue) in rows(&self.preview["issues"]).iter().enumerate()
        {
            if let Some(message) = issue["message_ko"].as_str()
            {
                view = view.child(alert(format!("output-issue-{index}"),message.to_owned()));
            }
        }
        if self.mode == Mode::Step
        {
            return view.child(label("output-step-verification-pending","STEP 게시 후 별도 형상 재검수를 실행할 수 있습니다.".to_owned()))
                .child(label("output-step-count",format!("포함 형상 {}개 · 층 {}개 · 표면 {}개 · 환경 {}개",
                self.preview["shape_count"].as_u64().unwrap_or(0),self.preview["layer_count"].as_u64().unwrap_or(0),
                self.preview["surface_count"].as_u64().unwrap_or(0),self.preview["environment_count"].as_u64().unwrap_or(0))))
                .child(omissions(&self.preview["omissions"]));
        }
        let pages = rows(&self.preview["pages"]);
        let Some(page) = pages.get(self.page) else
        {
            return view;
        };
        let first_view = rows(&page["viewports"]).first();
        let heading = first_view.and_then(|view| view["label"].as_str())
            .or_else(|| rows(&page["primitives"]).iter().find_map(|item| item["text"].as_str()))
            .unwrap_or("연관 기술 도면");
        let mut caption = format!("종이 {} × {} mm · {} / {}쪽",
            page["width_mm"], page["height_mm"], self.page + 1, pages.len());
        if let Some(scale) = first_view.and_then(|view| view["transform"]["scale"].as_f64())
        {
            caption.push_str(&format!(" · 첫 뷰 축척 {scale}:1"));
        }
        let count = pages.len();
        view.child(div().id("output-paper-area").anchor_scroll(Some(self.paper_anchor.clone())).flex().flex_col().gap_2()
            .child(div().flex().items_center().flex_wrap().gap_2().child(label("output-paper-caption",caption.clone()))
                .when(self.page > 0, |nav| nav.child(control("output-previous-page","이전 쪽",183).track_focus(&self.previous_page)
                    .on_click(page_action(cx,false,count))))
                .when(self.page+1 < count, |nav| nav.child(control("output-next-page","다음 쪽",184).track_focus(&self.next_page)
                    .on_click(page_action(cx,true,count)))))
            .child(paper::preview_panel(Rc::new(page.clone()), format!("{heading} · {caption}"), "output-paper", 450.,
                Some(&self.paper_focus))))
            .child(div().flex().flex_col().gap_1().children(rows(&page["title_rows"]).iter().filter_map(|row| {
                let value = row["value"].as_str()?;
                if value.starts_with("개정 ") || value.starts_with("스냅샷 ")
                {
                    return None;
                }
                Some(div().text_sm().child(value.to_owned()))
            })))
            .child(omissions(&self.preview["omissions"]))
    }

    /// @brief 제조 출력과 재검수의 동일한 형식 이름을 보존 기록에 표시한다.
    fn record_title(&self, item: &Value) -> String
    {
        if self.mode == Mode::Pcb && let Some(format) = pcb::format_title(self.pcb.format())
        {
            let action = if item["operation_method"] == "export.verify" {"재검수"} else {"출력"};
            return format!("{format} {action}");
        }
        item["label"].as_str().unwrap_or("출력").to_owned()
    }

    fn output_detail(&self, cx: &mut Context<Workspace>) -> Div
    {
        let item = &self.detail;
        let title = self.record_title(item);
        let result = &item["result"];
        let report = &item["report"];
        let step = item["format"] == "step" || result.get("step_schema").is_some();
        let cam = item["profile"] == "rfad.exchange.cam/0.1";
        let mut view = panel().child(section_title("보존 출력 상세"))
            .child(label("output-detail-state",format!("{title} · {}",state(&item["state"]))))
            .child(control("output-close-record","검토 화면으로",181)
                .on_click(action(cx,|view,_,_| {view.detail = Value::Null; Ok(())})))
            .when_some(self.verify_button(cx),|view,button| view.child(button))
            .when_some(self.pcb_copy_control(cx),|view,controls| view.child(controls));
        if item["state"] == "completed"
        {
            let scope = if step
            {
                if report["verification"]["status"] == "passed_same_kernel"
                {
                    "별도 STEP 형상 재검수 통과 · 동일 OCCT 커널"
                }
                else if report["status"] == "passed_same_kernel"
                {
                    "게시 시 STEP 형상 확인 통과 · 동일 OCCT 커널"
                }
                else
                {
                    "STEP 형상 확인 · 동일 OCCT 커널"
                }
            }
            else if matches!(result["format"].as_str(),Some("kicad_pcb" | "kicad_mod"))
            {
                "KiCad 형상과 프로젝트 원본 대조"
            }
            else if cam
            {
                "Gerber · XNC · Job의 전층 및 완성 치수 대조"
            }
            else if item["format"] == "dxf" || result["format"] == "dxf"
            {
                "DXF 해석형 경계 및 원본 대조"
            }
            else if item["format"] == "pdf" || result["format"] == "pdf"
            {
                "PDF 종이·글꼴·좌표 대조"
            }
            else
            {
                "SVG 좌표 및 원본 대조"
            };
            view = view.child(label("output-detail-scope",scope.to_owned()));
            if cam && report["status"] == "passed_profile"
            {
                let reader = &report["reader"];
                if let (Some(files),Some(holes)) = (reader["files"].as_u64(),reader["holes"].as_u64())
                {
                    view = view.child(label("output-cam-verification",format!("형식 검수 통과 · 제조 파일 {files}개 · 완성 홀과 슬롯 {holes}개")));
                }
            }
            if step && let (Some(bodies), Some(solids)) = (result["body_count"].as_u64(), result["solid_count"].as_u64())
            {
                view = view.child(label("output-step-solids",format!("AP242 · 몸체 {bodies}개 · 솔리드 {solids}개")));
            }
        }
        if let Some(error) = item["error"]["message_ko"].as_str()
        {
            view = view.child(alert("output-record-error",error.to_owned()));
        }
        for (index,artifact) in rows(&result["artifacts"]).iter().enumerate()
        {
            if let Some(name) = artifact["uri"].as_str().and_then(|path| path.rsplit('/').next())
            {
                let bytes = &artifact["bytes"];
                let title = if cam
                {
                    format!("{name} · {} · {bytes} 바이트",pcb::cam_artifact_role(artifact))
                }
                else
                {
                    format!("{name} · {bytes} 바이트")
                };
                view = view.child(label(format!("output-artifact-{index}"),title));
                if (step || cam) && self.details_open && let Some(digest) = artifact["sha256"].as_str()
                {
                    view = view.child(label(format!("output-artifact-sha-{index}"),format!("{name} SHA-256 {digest}")));
                }
            }
        }
        let bodies = report.get("bodies").unwrap_or(&report["verification"]["bodies"]);
        for (index,body) in rows(bodies).iter().enumerate()
        {
            let count = body["solid_count"].as_u64().map_or_else(|| "미정".to_owned(),|number| number.to_string());
            view = view.child(label(format!("output-step-body-{index}"),format!("{} · 솔리드 {count}",
                body["label"].as_str().unwrap_or("출력 바디"))));
        }
        view.child(omissions(&item["omissions"]))
            .child(control("output-toggle-evidence","개정과 해시",182).aria_expanded(self.details_open)
                .on_click(action(cx,|view,_,_| {view.details_open = !view.details_open; Ok(())})))
            .when(self.details_open,|view| view
                .child(label("output-record-revision",format!("개정 {}",item["snapshot"]["revision_id"].as_str().unwrap_or("미기록"))))
                .child(label("output-record-manifest",format!("매니페스트 SHA-256 {}",
                    item["manifest_sha256"].as_str().or_else(|| result["source_manifest_sha256"].as_str()).unwrap_or("미기록"))))
                .when_some(result["source_manifest_sha256"].as_str(),|view,digest| {
                    view.child(label("output-source-manifest",format!("원래 게시 매니페스트 SHA-256 {digest}")))
                })
                .when_some(item["manifest"]["runtime"]["version"].as_str(),|view,version| {
                    view.child(label("output-step-runtime-version",format!("OCCT 작업자 {version}")))
                })
                .when_some(report["verification"]["reader"].as_str(),|view,reader| {
                    view.child(label("output-step-reader",format!("별도 읽기 도구 {reader}")))
                }))
    }
}

fn action(cx: &mut Context<Workspace>, run: impl Fn(&mut OutputView,&mut Project,&mut App) -> Result<()> + 'static)
    -> impl Fn(&ClickEvent,&mut Window,&mut App) + 'static
{
    cx.listener(move |workspace,_,_,cx| {
        workspace.edit_output(|view,project| {
            view.error = run(view,project,cx).err().map(|error| error.to_string());
        });
        cx.notify();
    })
}

/// @brief 첫 쪽이나 마지막 쪽에서 현재 버튼이 사라지기 전에 반대 버튼에 초점을 보낸다.
fn page_action(cx: &mut Context<Workspace>, next: bool, count: usize) -> impl Fn(&ClickEvent,&mut Window,&mut App) + 'static
{
    cx.listener(move |workspace,_,window,cx| {
        workspace.edit_output(|view,_| {
            if next
            {
                view.page = (view.page+1).min(count-1);
                if view.page+1 == count
                {
                    view.previous_page.focus(window,cx);
                }
            }
            else
            {
                view.page = view.page.saturating_sub(1);
                if view.page == 0
                {
                    view.next_page.focus(window,cx);
                }
            }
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
    control(id,name,index).aria_selected(selected).when(selected,|button| button.bg(rgb(0xe5eefc)))
}

fn choice(id: String, text: String, selected: bool, index: isize) -> Stateful<Div>
{
    let id = SharedString::from(id);
    div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(text.clone()).aria_selected(selected)
        .tab_index(index).px_2().py_1().text_sm().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
        .focus(|style| style.border_color(rgb(0x125ca5))).hover(|style| style.bg(rgb(0xdceaf8)))
        .when(selected,|button| button.bg(rgb(0xe5eefc))).cursor_pointer().child(text)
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
        .children(rows.iter().enumerate().map(|(index,row)| {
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
