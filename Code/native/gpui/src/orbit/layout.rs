//! @brief 레이어, 정투영 및 봉인한 실행의 속성을 나누고 좁은 창은 한 열로 표시한다.

use super::*;
use controls::{Controls, action};
use gpui::Div;

const LINE: u32 = 0xd5deea;

/// @brief 수동 스크롤은 높이에 반영하지 않고 카메라와 몸체 탐색에 필요한 실제 줄 높이를 남긴다.
fn available_height(bottom: Pixels, top: Pixels, offset: Pixels, below: Pixels, section: bool) -> Pixels
{
    let minimum = if section { px(84.) } else { px(108.) };
    (bottom - (top - offset) - below - px(6.)).max(minimum)
}

/// @brief 도구·갱신 안내의 줄바꿈과 작업 도크 경계를 반영해 다음 투영 높이를 정한다.
fn fit_canvas(canvas: Div, height: Pixels, requested: Pixels, cx: &Context<Workspace>) -> Div
{
    let workspace = cx.weak_entity();
    canvas.on_children_prepainted(move |rows, window, cx|
    {
        let (Some(workspace), [image, _, navigation, ..]) = (workspace.upgrade(), rows.as_slice()) else { return };
        let view = workspace.read(cx);
        let Some(orbit) = view.orbit.as_ref() else { return };
        let Some(targets) = orbit.controls.as_ref() else { return };
        let bounds = view.scroll.bounds();
        if bounds.size.height <= px(0.) { return; }
        let limit = available_height(bounds.bottom(), image.top(), view.scroll.offset().y,
            navigation.bottom() - image.bottom(), orbit.section.is_some());
        let previous = targets.max_height.replace(Some(limit));
        if previous.is_none_or(|old| (old - limit).abs() > px(0.5)) && (height - requested.min(limit)).abs() > px(0.5)
        {
            window.on_next_frame(|window, _| window.refresh());
        }
    })
}

impl OrbitView
{
    /// @brief 같은 실행을 다시 열 때 식별자와 메시가 모두 일치해야 기존 화면을 재사용한다.
    pub(super) fn same_mesh(&self, latest: &CadMesh) -> bool
    {
        latest.run_id == self.mesh.run_id && latest.revision_id == self.revision()
            && latest.bodies.len() == self.mesh.bodies.len()
            && latest.bodies.iter().zip(&self.mesh.bodies).all(|(a, b)|
            {
                a.identity == b.identity && a.vertices == b.vertices && a.triangles == b.triangles
            })
    }

    /// @brief 열려 있는 메시를 새 작업으로 교체하지 않고 마지막 완료 자료와 다시 대조한다.
    pub(crate) fn recheck(&mut self, result: Result<Option<CadMesh>>)
    {
        self.notice = Some(match result
        {
            Ok(Some(latest)) if self.same_mesh(&latest) =>
            {
                *self.frame.borrow_mut() = None;
                ("완료한 CAD 원본을 다시 확인했습니다. 표시와 선택을 유지합니다.".to_owned(), false)
            }
            Ok(Some(_)) => ("최근 완료한 CAD와 다릅니다. 작업 목록에서 해당 형상을 여십시오.".to_owned(), true),
            Ok(None) => ("다시 확인할 완료 CAD가 없습니다. 현재 보기를 유지합니다.".to_owned(), true),
            Err(error) => (format!("CAD 원본을 다시 확인하지 못했습니다. {error}"), true),
        });
    }

    pub(crate) fn render(
        &mut self, saved: Uuid, head: Uuid, drawing: &Drawing, error: Option<String>,
        window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Div
    {
        if self.section.is_some()
        {
            self.focused = false;
        }
        let n = self.layers.len();
        self.controls.get_or_insert_with(|| Controls::new(n, window, cx));
        let targets = self.controls.as_ref().expect("3D 조작 초점이 필요합니다.");
        let viewport = window.viewport_size();
        let compact = viewport.width < px(850.);
        let compact_section = compact && self.section.is_some();
        let stacked = viewport.width < px(600.);
        let requested = (viewport.height * 0.49).clamp(px(250.), px(590.));
        let height = targets.max_height.get().map_or(requested, |limit| limit.min(requested));
        let visible = self.visible_indices().len();
        let camera = self.camera;
        let fit = if self.fitted && self.chosen.is_some()
        {
            "선택 맞춤"
        }
        else
        {
            "전체 기준"
        };
        let caption = format!("정투영 · {fit} · 회전 {:.1}° · 고도 {:.1}° · 배율 {:.0}%",
            camera.azimuth.to_degrees(), camera.elevation.to_degrees(), camera.zoom * 100.);
        let canvas = div().flex().flex_col().min_w_0().gap_1()
            .when(stacked, |view| view.w_full())
            .when(!stacked, |view| view.flex_1())
            .child(self.projection(targets, visible, height, cx))
            .child(div().flex().flex_wrap().gap_x_2().text_size(px(13.)).line_height(px(18.))
                .child(label("cad-camera", caption).text_size(px(13.)))
                .when(self.focused || compact, |row| row.child(label(
                    if self.focused { "cad-focus-selection" } else { "cad-selection-summary" },
                    self.selection_text().0).text_size(px(13.)).text_color(rgb(0x104c95)))))
            .child(self.navigation(targets, drawing, visible, cx)
                .when(compact, |bar| bar.text_size(px(13.)).line_height(px(18.))))
            .when_some(self.source_error.clone().or(error), |panel, message|
            {
                panel.child(div().id("cad-source-error").accessibility_id("cad-source-error")
                    .role(Role::Alert).aria_label(message.clone()).p_1().bg(rgb(0xffeeee))
                    .text_color(rgb(0x912622)).child(message))
            })
            .child(controls::key_guide());
        let canvas = fit_canvas(canvas, height, requested, cx);
        let layers = self.layer_list(targets, cx)
            .when(compact, |panel| panel.text_size(px(13.)).line_height(px(18.)).gap_1())
            .when(stacked, |panel| panel.w_full())
            .when(!stacked, |panel| panel.w(px(160.)).flex_none());
        let properties = self.properties(saved, head, visible, targets, cx)
            .when(compact, |panel| panel.w_full())
            .when(!compact, |panel| panel.w(px(224.)).flex_none());
        let mut row = div().w_full().min_w_0().flex().gap_2().when(stacked, |row| row.flex_col());
        row = if self.focused
        {
            row.child(canvas)
        }
        else if stacked
        {
            row.child(canvas).child(layers)
        }
        else
        {
            row.child(layers).child(canvas)
        };
        if !self.focused
        {
            if compact
            {
                row = div().w_full().min_w_0().flex().flex_col().gap_2().child(row);
            }
            row = row.child(properties);
        }
        div().w_full().min_w_0().text_sm().text_color(rgb(0x20344c)).flex().flex_col().gap_2()
            .when(compact_section, |panel| panel.gap(px(4.)))
            .child(self.toolbar(targets, cx).when(compact_section, |bar|
            {
                bar.text_size(px(13.)).line_height(px(18.)).gap(px(2.))
            }))
            .when_some(self.notice.clone(), |panel, (text, failed)|
            {
                panel.child(div().id("cad-refresh-status").accessibility_id("cad-refresh-status")
                    .role(if failed { Role::Alert } else { Role::Status }).aria_label(text.clone())
                    .p_1().bg(rgb(if failed { 0xffeeee } else { 0xeaf3ff })).child(text))
            })
            .when_some(self.section.as_mut(), |panel, section| panel.child(section.render(self.envelope, compact, window, cx)))
            .child(row)
    }

    /// @brief 3D 표시 체크 상자는 원본 도체의 해석·출력 조건 및 2D 보기를 수정하지 않는다.
    fn layer_list(&self, targets: &Controls, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(LINE)).bg(rgb(0xffffff))
            .child(section_title("레이어").text_sm())
            .child(div().id("cad-layer-list").accessibility_id("cad-layer-list").role(Role::Group)
                .aria_label("3D 레이어 표시").flex().flex_wrap().gap_1()
                .children(self.layers.iter().enumerate().map(|(index, (id, title))|
                {
                    let id = *id;
                    let button = layer_control(format!("cad-layer-{id}").into(), title,
                        !self.hidden_layers.contains(&id), 42 + index as isize);
                    targets.layers[index].track(action(button, cx, move |workspace, _, cx|
                    {
                        if let Some(orbit) = &mut workspace.orbit
                        {
                            orbit.toggle_layer(id);
                            cx.notify();
                        }
                    }))
                })))
            .child(label("cad-layer-policy", "3D 표시만 변경합니다. 해석과 출력 범위는 유지합니다.".to_owned()))
    }

    /// @brief 원본이 하나로 확정되는 몸체만 현재 도면으로 연결한다.
    fn navigation(&self, targets: &Controls, drawing: &Drawing, visible: usize, cx: &mut Context<Workspace>) -> Div
    {
        let source = self.chosen.and_then(|index|
        {
            match self.mesh.bodies[index].identity.source_entity_ids.as_slice()
            {
                [id] if drawing.has_entity(*id) => Some(*id),
                _ => None,
            }
        });
        let step = |back: bool, id: &'static str, title: &'static str, cx: &mut Context<Workspace>|
        {
            let index = usize::from(!back);
            let button = control(id, title, 76 + index as isize);
            targets.body[index].track(action(button, cx, move |workspace, _, cx| workspace.step_cad_body(back, cx)))
        };
        div().min_w_0().child(div().id("cad-body-navigation").accessibility_id("cad-body-navigation")
            .role(Role::Group).aria_label("보이는 3D 몸체 선택").flex().flex_wrap().gap_1()
            .when(visible != 0, |bar| bar
                .child(step(true, "cad-body-previous", "이전 몸체 선택", cx))
                .child(step(false, "cad-body-next", "다음 몸체 선택", cx)))
            .when_some(source, |bar, source|
            {
                let button = control("cad-show-source", "2D 설계에서 원본 찾기", 78);
                bar.child(targets.body[2].track(action(button, cx, move |workspace, window, cx|
                {
                    workspace.locate_cad_source(source, window, cx);
                })))
            }))
    }
}

#[cfg(test)]
mod tests
{
    use super::{available_height, px};

    /// @brief 창 아래쪽과 실제 도구 높이만 반영한다. 아래로 내린 뒤에도 투영은 바뀌지 않는다.
    #[test]
    fn projection_keeps_room_for_body_controls_while_scrolling()
    {
        let height = available_height(px(600.), px(320.), px(0.), px(60.), false);
        assert_eq!(height, px(214.));
        assert_eq!(height, available_height(px(600.), px(180.), px(-140.), px(60.), false));
        assert_eq!(available_height(px(600.), px(370.), px(0.), px(60.), false), px(164.));
        assert_eq!(available_height(px(600.), px(510.), px(0.), px(60.), false), px(108.));
    }

    /// @brief 단면 입력과 오류 안내가 늘어난 만큼만 줄이고 작업대 스크롤 때 선의 배율은 유지한다.
    #[test]
    fn cut_controls_and_error_rows_share_the_viewport_with_the_projection()
    {
        let normal = available_height(px(336.), px(152.), px(0.), px(60.), true);
        let error = available_height(px(336.), px(170.), px(0.), px(60.), true);
        assert_eq!(normal - error, px(18.));
        assert_eq!(error, px(100.));
        assert_eq!(error, available_height(px(336.), px(130.), px(-40.), px(60.), true));
        assert_eq!(available_height(px(336.), px(245.), px(0.), px(60.), true), px(84.));
    }
}
