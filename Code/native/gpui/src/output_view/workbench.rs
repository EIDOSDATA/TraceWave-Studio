//! @brief 왼쪽 봉인 원본과 이력, 중앙 기술 도면, 오른쪽 출력 조건을 창 폭에 맞춰 배치한다.

use super::*;
use gpui::Pixels;

/// @brief 본문을 움직이지 않고 원본 목록과 출력 옵션을 각각 스크롤한다.
pub(super) struct Panels
{
    pub(super) left: ScrollHandle,
    right: ScrollHandle,
    source_rows: Vec<FocusTarget>,
    record_rows: Vec<FocusTarget>,
}

impl Panels
{
    /// @brief 도면의 현재 쪽과 별도로 스크롤 위치를 유지한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        // 원본과 이력은 각각 한 쪽에 25행이며 앞뒤 이동과 저장 개정 고정도 같은 목록에 있다.
        Self
        {
            left: ScrollHandle::new(),
            right: ScrollHandle::new(),
            source_rows: (28..=55).map(|order| FocusTarget::new(order, window, cx)).collect(),
            record_rows: (80..=107).map(|order| FocusTarget::new(order, window, cx)).collect(),
        }
    }

    /// @brief 화면에 보이는 봉인 원본 또는 보존 출력 단추를 기존 탭 순서대로 추적한다.
    pub(super) fn source_button(&self, order: isize, button: Stateful<Div>) -> Div
    {
        let target = match order
        {
            28..=55 => &self.source_rows[(order - 28) as usize],
            80..=107 => &self.record_rows[(order - 80) as usize],
            _ => return div().min_w_0().child(button),
        };
        target.track_in_panel(button, &self.left)
    }
}

/// @brief 좁은 화면에서는 종이의 남은 폭을 보장하기 위해 양쪽 영역을 위아래로 배치한다.
pub(super) fn widths(width: Pixels) -> Option<(Pixels, Pixels)>
{
    if width >= px(1180.)
    {
        Some((px(248.), px(260.)))
    }
    else if width >= px(920.)
    {
        Some((px(196.), px(216.)))
    }
    else
    {
        None
    }
}

impl OutputView
{
    /// @brief 본창 기록자와 본문 스크롤을 공유하며 별도 출력용 프로젝트는 열지 않는다.
    pub(crate) fn render_workspace(
        &self, project: &Project, content: Stateful<Div>, width: Pixels, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let workspace = div().id("output-workspace").accessibility_id("output-workspace")
            .role(Role::Group).aria_label("출력 작업대").w_full().min_w_0().text_sm()
            .flex().flex_col().flex_1().min_h_0()
            .child(self.tabs(cx).flex_none().w_full().bg(rgb(0xffffff)).px_2().pt_1());
        let header = div().w_full().min_w_0().flex().flex_col().gap_2()
            .when_some(self.work_status(cx), |panel, status| panel.child(status));
        let mut error = self.error.clone().map(|message| alert("output-error", message)
            .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).p_2());
        let (sources, options, center) = if self.mode == Mode::Handoff
        {
            let options = widths(width).map(|_| &self.panels.right);
            self.render_handoff(project, options, error.take(), cx)
        }
        else
        {
            let sources = div().child(self.sources(project, cx)).child(self.records(cx));
            (sources, self.options(cx), self.center(cx))
        };
        let left = div().id("output-source-panel").accessibility_id("output-source-panel")
            .role(Role::Group).aria_label("출력 원본과 보존 출력").min_h_0().flex_none()
            .p_2().border_r_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .overflow_y_scroll().track_scroll(&self.panels.left)
            .child(sources);
        let right = div().id("output-properties").accessibility_id("output-properties")
            .role(Role::Group).aria_label("출력 기준과 속성").flex_none().p_2()
            .border_l_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .child(options);
        let body = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(header.children(error)).child(center);
        let content = content.text_sm().text_color(rgb(0x20344c)).bg(rgb(0xffffff));
        let desk = div().w_full().min_w_0().flex();
        if let Some((left_width, right_width)) = widths(width)
        {
            return workspace.child(desk.flex_1().min_h_0()
                .child(left.w(left_width)).child(content.child(body))
                .child(right.w(right_width).min_h_0().overflow_y_scroll().track_scroll(&self.panels.right)));
        }
        workspace.child(content.child(desk.flex_col().gap_2()
            .child(left.w_full().max_h(px(172.))).child(body).child(right.w_full())))
    }

    /// @brief 탭 전환에 검토 초기화 규칙과 현재 출력 이력 필터를 적용한다.
    fn tabs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let modes = [("output-drawing", "기술 도면", Mode::Drawing), ("output-step", "STEP", Mode::Step),
            ("output-pcb", "PCB와 CAM", Mode::Pcb), ("output-handoff", "보고서 및 인계", Mode::Handoff)];
        div().id("output-tabs").accessibility_id("output-tabs").role(Role::TabList)
            .aria_label("출력 종류").flex().flex_wrap().gap_1().border_b_1().border_color(rgb(0xd5deea))
            .children(modes.into_iter().enumerate().map(|(index, (id, title, mode))|
            {
                let selected = self.mode == mode;
                let button = control(id, title, 24 + index as isize).role(Role::Tab).aria_selected(selected)
                    .rounded(px(0.)).border_color(rgb(0xffffff)).border_b_2().bg(rgb(0xffffff))
                    .when(selected, |button| button.border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                    .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x1157b3)));
                command(button, cx, move |view, project, cx|
                {
                    if mode != view.mode && let Some(focus) = view.pending_pin_focus(cx)
                    {
                        return Ok(Some(focus));
                    }
                    view.select_mode(project, mode)?;
                    Ok(None)
                })
            }))
    }

    /// @brief 현재 편집과 봉인한 출력 입력을 분리하고 화면 포함 여부와 도면 목록을 구분한다.
    fn options(&self, cx: &mut Context<Workspace>) -> Div
    {
        // 보존 기록은 긴 안내 대신 한 줄로 범위를 표시해 선택한 몸체의 원본 수치를 함께 보인다.
        let scope = if self.mode == Mode::Step && self.detail.is_null()
        {
            "STEP 생성과 검수에는 계측기가 필요 없습니다. 제작 가능성과 실측 성능은 별도입니다."
        }
        else if self.mode == Mode::Step
        {
            "형상 검수 · 실측 별도"
        }
        else
        {
            "제작·실측 적합성 미확립"
        };
        let mut view = div().min_w_0().flex().flex_col().gap_2().child(section_title("출력 기준").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .child(label("output-physics", scope.to_owned()));
        if let Some(snapshot) = &self.snapshot
        {
            let source = self.context["source_name"].as_str().unwrap_or("봉인 원본");
            let name = self.context["source_revision_label"].as_str().unwrap_or("보존된 출력 스냅샷");
            view = view.child(label("output-selected",format!("선택 원본 · {source} · {name}")))
                .when_some(snapshot["revision_id"].as_str(), |panel, revision|
                {
                    panel.child(label("output-selected-revision", format!("출력 입력 개정 {revision}")))
                });
        }
        if self.mode == Mode::Drawing
        {
            view = view.child(label("output-visibility-policy", "화면에 보이는 층과 도면에 넣을 뷰를 따로 선택합니다.".to_owned()))
                .child(section_title("출력 형식").text_sm());
            if self.format == "pdf" && self.has_review(cx)
                && let Some(name) = self.preview["font"]["postscript_name"].as_str()
            {
                view = view.child(label("output-pdf-font",format!("PDF 포함 글꼴 · {name}")));
            }
            view = view.child(div().flex().flex_wrap().gap_1().children(DRAWING_FORMATS.into_iter().enumerate().map(|(index,(id,format,title))|
            {
                tab(id,title,110+index as isize,self.format == format).on_click(drawing_change(cx,move |view,project,_|
                {
                    view.select_work_format(project,format)
                }))
            })));
            view = view.child(section_title("용지와 방향").text_sm())
                .child(div().flex().flex_wrap().gap_1().children(SHEETS.into_iter().enumerate().map(|(index,(id,sheet))|
                {
                tab(id,sheet,113+index as isize,self.options["sheet"] == sheet).on_click(drawing_change(cx,move |view,_,_|
                {
                    if view.options["sheet"] != sheet
                    {
                        view.options["sheet"] = json!(sheet);
                        view.invalidate();
                    }
                    Ok(())
                }))
            })));
            view = view.child(div().flex().flex_wrap().gap_1().children(ORIENTATIONS.into_iter().enumerate().map(|(index,(id,orientation,title))|
            {
                tab(id,title,115+index as isize,self.options["orientation"] == orientation).on_click(drawing_change(cx,move |view,_,_|
                {
                    if view.options["orientation"] != orientation
                    {
                        view.options["orientation"] = json!(orientation);
                        view.invalidate();
                    }
                    Ok(())
                }))
            })));
            view = view.child(label("output-scale-label", "축척 · 종이 대 모델".to_owned()));
            if self.pin_pending(cx)
            {
                let scale = self.reviewed_scale.as_deref().unwrap_or_default();
                view = view.child(label("output-scale-held", format!("{scale} · 좌표 편집 중")));
            }
            else
            {
                view = view.child(self.scale.clone());
            }
            view = view.child(div().flex().flex_wrap().gap_1().children([
                ("output-dimensions","치수","dimensions"),("output-notes","주석","notes")].into_iter().enumerate().map(|(index,(id,title,key))|
                {
                tab(id,title,118+index as isize,self.options[key] == true).on_click(drawing_change(cx,move |view,_,_|
                {
                    view.options[key] = json!(view.options[key] != true);
                    view.invalidate();
                    Ok(())
                }))
            })));
            if self.snapshot.is_some()
            {
                view = view.child(label("output-views-label","도면 뷰".to_owned()));
                view = view.child(tab("output-detail-edit","상세 영역",120,self.area.is_open())
                    .on_click(drawing_change(cx,|view,_,_|
                    {
                        view.detail = Value::Null;
                        view.details_open = false;
                        view.area.toggle(&view.options);
                        Ok(())
                    })));
                view = view.child(control("output-annotation-edit","참조 치수 설정",121).aria_expanded(self.annotations.is_open())
                    .on_click(drawing_change(cx,|view,_,_|
                    {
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
                        .on_click(drawing_change(cx,move |view,_,_| view.update_view(&kind))));
                }
            }
        }
        else if self.mode == Mode::Step
        {
            let status = if self.work.has_worker()
            {
                "OCCT 실행 파일 확인됨"
            }
            else
            {
                "OCCT 실행 파일을 찾을 수 없습니다. 보존 기록은 열 수 있습니다."
            };
            view = view.child(label("output-cad-runtime",status.to_owned()))
                .child(label("output-step-basis","STEP AP242 · mm · 프로젝트 원점".to_owned()))
                .child(self.step.properties(&self.detail, self.snapshot.as_ref()));
        }
        else if self.mode == Mode::Pcb
        {
            view = view.child(self.manufacturing_basis());
        }
        view
    }

}
