//! @brief 출력에 넣을 뷰와 도면의 표시 시야를 분리하고 검토·쪽 이동의 초점을 제어한다.

use super::*;
use crate::workspace::named_control;
use gpui::KeyDownEvent;
use viewport::{Move, Viewport};

/// @brief 작업 영역의 실제 높이에서 위아래 여백을 빼되 일반 창의 종이 크기는 유지한다.
fn paper_layout(width: f32, height: f32) -> (bool, f32)
{
    if height <= 0.
    {
        return (false, 450.);
    }
    let beside = width >= 590. && height < 680.;
    (beside, (height - 16.).clamp(100., 450.))
}

impl OutputView
{
    fn paper_layout(&self) -> (bool, f32)
    {
        let area = self.paper_area.bounds().size;
        paper_layout(f32::from(area.width), f32::from(area.height))
    }

    pub(super) fn position_beside_paper(&self) -> bool
    {
        self.paper_layout().0
    }

    /// @brief 미리보기는 코어의 실제 쪽과 벡터를 사용하고 게시와 검수는 별도 명령으로 남긴다.
    pub(super) fn center(&self, cx: &mut Context<Workspace>) -> Div
    {
        if !self.detail.is_null()
        {
            return self.output_detail(cx);
        }
        if self.mode == Mode::Pcb
        {
            return self.manufacturing(cx);
        }
        let heading = if self.mode == Mode::Drawing
        {
            "기술 도면"
        }
        else if self.mode == Mode::Step
        {
            "STEP 생성과 검수"
        }
        else
        {
            "출력 검토"
        };
        let mut view = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(div().flex().items_center().flex_wrap().gap_2().child(section_title(heading))
                .when(self.snapshot.is_some(), |line|
                {
                    let button = control("output-review", "출력 내용 검토", 180)
                        .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce));
                    line.child(self.review_focus.track(command(button, cx, |view, project, cx|
                    {
                        if let Some(focus) = view.pending_pin_focus(cx)
                        {
                            return Ok(Some(focus));
                        }
                        view.review(project, cx)?;
                        if view.mode == Mode::Drawing && !rows(&view.preview["pages"]).is_empty()
                        {
                            return Ok(Some(view.paper_focus.clone()));
                        }
                        Ok(Some(view.review_focus.handle()))
                    })))
                })
                .when_some(self.publish_button(cx), |line, button| line.child(button))
                .when(self.pin_pending(cx), |line| line.child(label("output-publish-held",
                    "치수 좌표를 고정하거나 되돌린 뒤 게시하세요.".to_owned()).text_color(rgb(0x794500)))));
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
            view = view.child(label("output-review-required", message.to_owned()));
            if self.mode == Mode::Drawing && self.snapshot.is_some()
            {
                view = view.child(self.arrangement(cx));
            }
            return view;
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
                .child(omissions(&self.preview["omissions"]))
                .child(self.step.preview(&self.preview));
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
        let mut caption = format!("용지 {} × {} mm · {}쪽 · 총 {}쪽",
            page["width_mm"], page["height_mm"], self.page + 1, pages.len());
        if let Some(scale) = first_view.and_then(|view| view["transform"]["scale"].as_f64())
        {
            caption.push_str(&format!(" · 첫 뷰 축척 {scale}:1"));
        }
        let display = self.viewport.label();
        let heading = heading.replace(" / ", " · ");
        let title = format!("{heading} · {caption} · {display}");
        let (beside, height) = self.paper_layout();
        let canvas = paper::preview_at(Rc::new(page.clone()), title, "output-paper", height,
            Some(&self.paper_focus), self.viewport);
        let editor = if beside { self.position_editor(cx) } else { None };
        let preview = div().id("output-paper-preview").w_full().min_w_0().flex().items_start().gap_2()
            // 축소한 종이의 위쪽 테두리가 배율 변환 시 작업 영역 밖으로 반올림되지 않게 한다.
            .when(height < 450. || beside, |row| row.pt_1().anchor_scroll(Some(self.paper_anchor.clone())))
            .child(div().flex_1().min_w_0().child(canvas))
            .when_some(editor, |row, input| row.child(div().flex_none().w(gpui::relative(0.71)).min_w_0().child(input)));
        let paper = div().id("output-paper-area")
            .when(!beside && height >= 450., |paper| paper.anchor_scroll(Some(self.paper_anchor.clone())))
            .w_full().min_w_0().flex().flex_col().gap_2().on_key_down(cx.listener(view_key))
            .child(div().flex().items_center().flex_wrap().gap_2().child(label("output-paper-caption", caption))
                .when(self.page > 0, |nav| nav.child(self.page_button(false, cx)))
                .when(self.page + 1 < pages.len(), |nav| nav.child(self.page_button(true, cx))))
            .child(preview)
            .child(label("output-screen-scale", display))
            .child(self.display_buttons(cx))
            .child(label("output-paper-shortcuts", "도면에서 + 확대 · − 축소 · 방향키 이동 · Home 전체 맞춤".to_owned()));
        view.child(paper)
            .child(div().flex().flex_col().gap_1().children(rows(&page["title_rows"]).iter().enumerate().filter_map(|(index, row)|
            {
                let value = row["value"].as_str()?;
                if value.starts_with("개정 ") || value.starts_with("스냅샷 ")
                {
                    return None;
                }
                Some(label(format!("output-paper-title-{index}"), drawing_title::display(value)))
            })))
            .child(omissions(&self.preview["omissions"]))
            .child(self.arrangement(cx))
    }

    /// @brief 첫 쪽과 마지막 쪽에서 사라진 단추 대신 남아 있는 이동 단추로 초점을 넘긴다.
    fn page_button(&self, next: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let button = if next
        {
            control("output-next-page", "다음 쪽", 184).track_focus(&self.next_page)
        }
        else
        {
            control("output-previous-page", "이전 쪽", 183).track_focus(&self.previous_page)
        };
        command(button, cx, move |view, _, cx|
        {
            let count = rows(&view.preview["pages"]).len();
            if !view.has_review(cx) || view.mode != Mode::Drawing || !view.detail.is_null()
            {
                return Ok(None);
            }
            let Some((page, forward)) = page_destination(view.page, count, next) else
            {
                return Ok(None);
            };
            view.page = page;
            view.viewport = Viewport::default();
            let focus = if forward
            {
                view.next_page.clone()
            }
            else
            {
                view.previous_page.clone()
            };
            Ok(Some(focus))
        })
    }

    /// @brief 도면 조작은 실제 표시 영역으로 다시 초점을 보낸다.
    fn display_buttons(&self, cx: &mut Context<Workspace>) -> Div
    {
        let buttons = [("output-zoom-in", "확대", Move::In), ("output-zoom-out", "축소", Move::Out),
            ("output-zoom-fit", "전체 맞춤", Move::Fit), ("output-pan-left", "왼쪽", Move::Left),
            ("output-pan-right", "오른쪽", Move::Right), ("output-pan-up", "위로", Move::Up),
            ("output-pan-down", "아래로", Move::Down)];
        div().flex().flex_wrap().gap_1().children(buttons.into_iter().enumerate().map(|(index, (id, name, movement))|
        {
            let button = control(id, name, 251 + index as isize);
            command(button, cx, move |view, _, cx|
            {
                if view.mode != Mode::Drawing || !view.detail.is_null() || !view.has_review(cx)
                {
                    return Ok(None);
                }
                view.viewport.apply(movement);
                Ok(Some(view.paper_focus.clone()))
            })
        }))
    }

    /// @brief 출력 뷰 번호와 이름은 프로젝트의 실제 층 또는 사용자가 정한 상세 이름을 따른다.
    fn view_name(&self, view: &Value) -> String
    {
        let name = match view["kind"].as_str()
        {
            Some("outline") => Some("기판 외형"),
            Some("stackup") => Some("적층 단면"),
            Some("detail") => view["label"].as_str(),
            Some("layer") => rows(&self.context["layers"]).iter().find(|layer| layer["id"] == view["layer_id"])
                .and_then(|layer| layer["name"].as_str()),
            _ => None,
        };
        name.unwrap_or("이름 미기록").to_owned()
    }

    /// @brief 출력 순서를 옮겨도 같은 층의 치수·고정 좌표·상세 경계는 유지한다.
    fn arrangement(&self, cx: &mut Context<Workspace>) -> Div
    {
        let views = rows(&self.options["views"]);
        let mut panel = div().flex().flex_col().gap_1().border_t_1().border_color(rgb(0xd5deea)).pt_2()
            .child(section_title("도면 뷰 순서").text_sm())
            .child(label("output-view-order", format!("출력 뷰 {}개 · 홀 표는 해당 뷰에 이어집니다.", views.len())));
        for (index, item) in views.iter().enumerate()
        {
            let Some(target) = self.order_focus.get(index) else
            {
                continue;
            };
            let name = self.view_name(item);
            let title = format!("{} · {name}", index + 1);
            let id = format!("output-order-item-{index}");
            let label = div().id(id.clone()).accessibility_id(id).role(Role::Group).aria_label(title.clone())
                .px_2().py_1().border_l_2().border_color(rgb(0xd5deea))
                .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))).child(title);
            let mut row = div().flex().flex_wrap().gap_2().items_center().child(target.track(label));
            for (next, suffix, direction) in [(false, "prev", "앞으로"), (true, "next", "뒤로")]
            {
                if (next && index + 1 >= views.len()) || (!next && index == 0)
                {
                    continue;
                }
                let id = format!("output-view-{suffix}-{index}");
                let title = format!("{name} {direction}");
                let expected = item.clone();
                let button = named_control(id, direction, 270 + 2 * index as isize + next as isize).aria_label(title);
                row = row.child(command(button, cx, move |view, _, cx|
                {
                    if let Some(focus) = view.pending_pin_focus(cx)
                    {
                        return Ok(Some(focus));
                    }
                    let views = view.options["views"].as_array_mut().ok_or(Error::Schema("도면 뷰가 없습니다."))?;
                    let index = reorder(views, index, next, &expected)?;
                    view.invalidate();
                    Ok(Some(view.order_focus[index].handle()))
                }));
            }
            panel = panel.child(row);
        }
        panel
    }
}

/// @brief 쪽수에 맞는 위치와 이동 후 남는 단추 방향을 함께 결정한다.
pub(super) fn page_destination(page: usize, total: usize, next: bool) -> Option<(usize, bool)>
{
    if page >= total
    {
        return None;
    }
    let dest = if next
    {
        page.checked_add(1)?
    }
    else
    {
        page.checked_sub(1)?
    };
    if dest >= total
    {
        return None;
    }
    Some((dest, dest == 0 || (next && dest + 1 < total)))
}

/// @brief 이전 렌더링에서 뒤늦게 도착한 이동 명령으로 다른 층을 옮기지 않는다.
pub(super) fn reorder(views: &mut [Value], index: usize, next: bool, expected: &Value) -> Result<usize>
{
    if views.len() > 8 || views.get(index) != Some(expected)
    {
        return Err(Error::Conflict("도면 뷰가 변경되었습니다. 이동할 뷰를 다시 확인하세요."));
    }
    let (dest, _) = page_destination(index, views.len(), next).ok_or(Error::Schema("더 이동할 도면 뷰가 없습니다."))?;
    views.swap(index, dest);
    Ok(dest)
}

/// @brief 본문 단축키는 종이 자체에 초점이 있고 조합 키가 눌리지 않은 경우에만 처리한다.
fn view_key(workspace: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform
    {
        return;
    }
    let Some(movement) = Move::key(event.keystroke.key.as_str()) else
    {
        return;
    };
    let changed = workspace.edit_output(|view, _|
    {
        if view.mode != Mode::Drawing || !view.paper_focus.is_focused(window) || !view.has_review(cx)
        {
            return false;
        }
        view.viewport.apply(movement);
        true
    });
    if changed == Some(true)
    {
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::paper_layout;

    /// @brief 작은 작업대는 편집기와 종이를 나란히 두고 일반 창의 미리보기는 줄이지 않는다.
    #[test]
    fn paper_uses_the_remaining_workspace_after_tabs_and_dock()
    {
        assert_eq!(paper_layout(692., 290.), (true, 274.));
        assert_eq!(paper_layout(692., 390.), (true, 374.));
        assert_eq!(paper_layout(490., 380.), (false, 364.));
        assert_eq!(paper_layout(1098., 700.), (false, 450.));
        assert_eq!(paper_layout(692., 90.), (true, 100.));
        assert_eq!(paper_layout(0., 0.), (false, 450.));
    }
}
