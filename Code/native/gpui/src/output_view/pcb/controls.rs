//! @brief 봉인한 원본에서 KiCad 형식과 전층 CAM 관점을 선택하고 검토로 이동한다.

use super::*;
use crate::workspace::control_frame_base;
use selection::PAGE;
use gpui::KeyDownEvent;

/// @brief 표시 순서대로 순환하고 처음과 끝으로 바로 이동한다. 보조키는 작업대에 맡긴다.
fn destination(index: usize, key: &str, modified: bool) -> Option<usize>
{
    if modified || index >= TABS.len()
    {
        return None;
    }
    match key
    {
        "left" => Some((index + TABS.len() - 1) % TABS.len()),
        "right" => Some((index + 1) % TABS.len()),
        "home" => Some(0),
        "end" => Some(TABS.len() - 1),
        _ => None,
    }
}

/// @brief 현재 탭 목록에 실제 초점이 있을 때만 기존 형식 선택 절차를 실행한다.
fn tab_key(
    workspace: &mut Workspace, index: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let stroke = &event.keystroke;
    let Some(next) = destination(index, &stroke.key, stroke.modifiers.modified()) else
    {
        return;
    };
    let focus = workspace.edit_output(|view, project|
    {
        if view.mode != Mode::Pcb || !view.detail.is_null() || !view.pcb.tabs[index].handle().is_focused(window)
        {
            return None;
        }
        match view.activate_tab(next, project)
        {
            Ok(handle) =>
            {
                view.error = None;
                Some(handle)
            }
            Err(error) =>
            {
                view.error = Some(error.to_string());
                Some(view.pcb.tabs[index].handle())
            }
        }
    }).flatten();
    if let Some(handle) = focus
    {
        handle.focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }
}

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
        let policy = if self.pcb.tab == Tab::Job
        {
            label("pcb-review-policy","표시 층과 무관하게 전층 출력 · 게시 후 보존 출력에서 별도 재검수".to_owned())
                .px_2().py_1()
        }
        else
        {
            label("pcb-review-policy",
                "표시 층을 바꿔도 출력 대상은 유지됩니다. 파일을 게시한 뒤 보존 출력에서 별도 재검수를 실행할 수 있습니다.".to_owned())
                .p_2()
        };
        contents.child(policy.bg(rgb(0xfff6e8)).text_color(rgb(0x865000)))
            .child(omissions(&self.preview["omissions"]))
    }

    /// @brief 세 제조 탭은 같은 전층 검토를 유지하고 KiCad와 오갈 때만 다른 형식을 읽는다.
    fn activate_tab(&mut self, index: usize, project: &Project) -> Result<FocusHandle>
    {
        self.select_pcb_tab(TABS[index].2, self.pcb.footprint_mode, project)?;
        Ok(self.pcb.tabs[index].handle())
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
                let target = &self.pcb.tabs[index];
                let handle = target.handle().tab_stop(selected);
                let button = button.track_focus(&handle).on_key_down(cx.listener(move |workspace, event, window, cx|
                {
                    tab_key(workspace, index, event, window, cx);
                }));
                target.track_input(command(button, cx, move |view, project, _|
                {
                    view.activate_tab(index, project).map(Some)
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

#[cfg(test)]
mod tests
{
    use super::{TABS, Tab, destination};

    /// @brief 탭 머리글의 순서와 양끝을 확인하고 수정키와 Tab 키는 소비하지 않는다.
    #[test]
    fn cam_tabs_follow_the_visible_order_and_leave_other_keys_alone()
    {
        for (from, key, expected) in [
            (1, "right", Tab::Drill), (2, "left", Tab::Gerber), (1, "end", Tab::Job),
            (3, "home", Tab::KiCad), (0, "left", Tab::Job), (3, "right", Tab::KiCad),
        ]
        {
            let index = destination(from, key, false).unwrap();
            assert_eq!(TABS[index].2, expected);
            assert_eq!(destination(from, key, true), None);
        }
        assert_eq!(destination(1, "tab", false), None);
        assert_eq!(destination(TABS.len(), "home", false), None);
    }
}
