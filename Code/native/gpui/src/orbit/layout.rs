//! @brief 레이어, 정투영 및 봉인한 실행의 속성을 나누고 좁은 창은 한 열로 표시한다.

use super::*;
use controls::{Controls, action};
use gpui::Div;

const LINE: u32 = 0xd5deea;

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
        let stacked = viewport.width < px(850.);
        let height = (viewport.height * 0.49).clamp(px(250.), px(590.));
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
            .child(label("cad-camera", caption))
            .when(self.focused, |panel| panel.child(label("cad-focus-selection", self.selection_text().0)))
            .child(self.navigation(targets, drawing, visible, cx))
            .when_some(self.source_error.clone().or(error), |panel, message|
            {
                panel.child(div().id("cad-source-error").accessibility_id("cad-source-error")
                    .role(Role::Alert).aria_label(message.clone()).p_1().bg(rgb(0xffeeee))
                    .text_color(rgb(0x912622)).child(message))
            })
            .child(label("cad-keys", "방향키 회전 · PageUp 확대 · PageDown 축소 · Enter 다음 몸체 · Home 전체 보기 · End 선택 맞춤".to_owned()));
        let layers = self.layer_list(targets, cx)
            .when(stacked, |panel| panel.w_full())
            .when(!stacked, |panel| panel.w(px(160.)).flex_none());
        let properties = self.properties(saved, head, visible, targets, cx)
            .when(stacked, |panel| panel.w_full())
            .when(!stacked, |panel| panel.w(px(224.)).flex_none());
        div().w_full().min_w_0().text_sm().text_color(rgb(0x20344c)).flex().flex_col().gap_2()
            .child(self.toolbar(targets, cx))
            .when_some(self.notice.clone(), |panel, (text, failed)|
            {
                panel.child(div().id("cad-refresh-status").accessibility_id("cad-refresh-status")
                    .role(if failed { Role::Alert } else { Role::Status }).aria_label(text.clone())
                    .p_1().bg(rgb(if failed { 0xffeeee } else { 0xeaf3ff })).child(text))
            })
            .when_some(self.section.as_ref(), |panel, section| panel.child(section.render(self.envelope, cx)))
            .child(div().w_full().min_w_0().flex().gap_2().when(stacked, |row| row.flex_col())
                .when(!self.focused, |row| row.child(layers))
                .child(canvas)
                .when(!self.focused, |row| row.child(properties)))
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
