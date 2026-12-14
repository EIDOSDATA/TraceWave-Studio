//! @brief 봉인한 원본에서 KiCad 형식과 전층 CAM 관점을 선택하고 검토로 이동한다.

use super::*;
use crate::workspace::control_frame_base;
use selection::PAGE;

impl OutputView
{
    /// @brief 상세 기록에서 돌아올 때 기존 그림이 없으면 검토 단추나 선택 탭으로 복귀한다.
    pub(in crate::output_view) fn pcb_return_focus(&self, cx: &App) -> Option<FocusHandle>
    {
        if self.has_review(cx) && self.pcb.tab == Tab::Drill && let Some(handle) = self.drill_focus()
        {
            return Some(handle);
        }
        if self.pcb.tab == Tab::Job && self.has_review(cx) && !self.preview["pcb_preview"].is_null()
        {
            return Some(self.pcb.job.heading.handle());
        }
        if self.has_review(cx) && matches!(self.pcb.tab, Tab::KiCad | Tab::Gerber)
            && !self.preview["pcb_preview"].is_null() && !rows(&self.preview["pages"]).is_empty()
        {
            return Some(self.pcb.picture.handle());
        }
        if self.snapshot.is_some() && self.pcb.ready()
        {
            return Some(self.review_focus.handle());
        }
        let index = TABS.iter().position(|entry| entry.2 == self.pcb.tab)?;
        Some(self.pcb.tabs[index].handle())
    }

    /// @brief 제목과 선택 탭 아래에 같은 입력으로 검토 및 게시할 동작만 노출한다.
    pub(in crate::output_view) fn manufacturing(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut contents = div().min_w_0().w_full().flex().flex_col().gap_2()
            .child(section_title(if self.pcb.tab == Tab::Job { "제조 파일 묶음" } else { "PCB와 CAM 교환" }))
            .child(self.pcb_tabs(cx));
        if self.pcb.tab == Tab::KiCad
        {
            contents = contents.child(self.kicad_selection(cx));
        }
        let mut actions = div().flex().flex_wrap().gap_2().items_center();
        if self.snapshot.is_some() && self.pcb.ready()
        {
            let review = control("output-review", "교환 내용 검토", 180)
                .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3))
                .focus(|style| style.border_color(rgb(0x20344c)));
            actions = actions.child(self.review_focus.track(command(review, cx, |view, project, cx|
            {
                view.review(project, cx)?;
                Ok(view.pcb_return_focus(cx))
            })));
        }
        if let Some(publish) = self.publish_button(cx)
        {
            actions = actions.child(publish);
        }
        contents = contents.child(actions);
        if !self.has_review(cx)
        {
            let tip = if self.snapshot.is_none()
            {
                "출력에 사용할 봉인 원본을 선택하십시오."
            }
            else if !self.pcb.ready()
            {
                "내보낼 풋프린트를 선택하십시오."
            }
            else
            {
                "교환 내용 검토에서 실제 포함과 파일 대응을 확인하십시오."
            };
            return contents.child(label("pcb-review-required", tip.to_owned()));
        }
        for (index, issue) in rows(&self.preview["issues"]).iter().enumerate()
        {
            if let Some(message) = issue["message_ko"].as_str()
            {
                contents = contents.child(alert(format!("pcb-issue-{index}"), message.to_owned())
                    .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)));
            }
        }
        if self.preview["pcb_preview"].is_null()
        {
            return contents;
        }
        contents = match self.pcb.tab
        {
            Tab::KiCad | Tab::Gerber => contents.child(self.pcb_picture(cx)),
            Tab::Drill => contents.child(self.drill_rows(cx)),
            Tab::Job => contents.child(self.job_rows(cx)),
        };
        contents.child(label("pcb-review-policy",
            "표시 층을 바꿔도 출력 대상은 유지됩니다. 파일을 게시한 뒤 보존 출력에서 별도 재검수를 실행할 수 있습니다.".to_owned())
            .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x865000)))
            .child(omissions(&self.preview["omissions"]))
    }

    /// @brief 네 탭의 선택 상태와 실행을 Windows 접근성 트리에 전달한다.
    fn pcb_tabs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id("pcb-tabs").accessibility_id("pcb-tabs").role(Role::TabList)
            .aria_label("PCB 및 CAM 교환 형식").flex().flex_wrap().gap_1()
            .border_b_1().border_color(rgb(0xd5deea)).bg(rgb(0xf4f7fb))
            .children(TABS.into_iter().enumerate().map(|(index, (id, name, tab))|
            {
                let selected = self.pcb.tab == tab;
                let button = control_frame_base(id, name, 112 + index as isize).child(name)
                    .role(Role::Tab).aria_selected(selected).px_3().py_2().text_sm()
                    .rounded(px(0.)).border_b_2().border_color(rgb(0xd5deea))
                    .when(selected, |button| button.bg(rgb(0xffffff))
                        .border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                    .hover(|button| button.bg(rgb(0xf0f5fc)))
                    .focus(|button| button.bg(rgb(0xe7f1ff)).border_color(rgb(0x1157b3)));
                self.pcb.tabs[index].track(command(button, cx, move |view, project, _|
                {
                    view.select_pcb_tab(tab, view.pcb.footprint_mode, project)?;
                    Ok(Some(view.pcb.tabs[index].handle()))
                }))
            }))
    }

    /// @brief 단독 부품에서는 선택한 봉인본의 실제 소유 항목만 제시한다.
    fn kicad_selection(&self, cx: &mut Context<Workspace>) -> Div
    {
        let kinds = [("pcb-board", "KiCad 보드", false), ("pcb-footprint", "단독 풋프린트", true)];
        let mut section = div().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().gap_1().children(kinds.into_iter().enumerate().map(|(index, (id, name, footprint))|
            {
                let button = tab(id, name, 116 + index as isize, self.pcb.footprint_mode == footprint);
                self.pcb.kinds[index].track(command(button, cx, move |view, project, _|
                {
                    view.select_pcb_tab(Tab::KiCad, footprint, project)?;
                    Ok(Some(view.pcb.kinds[index].handle()))
                }))
            })));
        if !self.pcb.footprint_mode || self.snapshot.is_none()
        {
            return section;
        }
        let owners = rows(&self.context["pcb"]["footprints"]);
        if owners.is_empty()
        {
            return section.child(label("pcb-footprints-empty", "고정 원본에 선언된 풋프린트가 없습니다.".to_owned()));
        }
        let list = &self.pcb.owners;
        for (index, row) in owners.iter().enumerate().skip(list.start).take(PAGE)
        {
            let Some(id) = uuid(&row["id"]) else
            {
                continue;
            };
            let name = row["name"].as_str().unwrap_or("풋프린트");
            let button = choice(format!("pcb-footprint-{index}"), name.to_owned(),
                self.pcb.footprint == Some(id), 118 + (index % PAGE) as isize);
            section = section.child(list.track(index, command(button, cx, move |view, _, _|
            {
                if view.pcb.format() != "kicad_mod" || uuid(&view.context["pcb"]["footprints"][index]["id"]) != Some(id)
                {
                    return Err(Error::Conflict("현재 원본에 연결된 부품을 다시 선택하십시오."));
                }
                if view.pcb.footprint != Some(id)
                {
                    view.pcb.footprint = Some(id);
                    view.pcb.clear_display();
                    view.invalidate();
                }
                Ok(None)
            })));
        }
        section.when(owners.len() > PAGE, |section| section.child(list.navigation(owners.len(), false, cx)))
    }
}
