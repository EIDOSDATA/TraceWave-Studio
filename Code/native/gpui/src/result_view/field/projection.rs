//! @brief 전계 표본을 유지하면서 해당 실행의 기판 상면만 선택적으로 겹쳐 본다.

use super::{FieldView, PlaneImage, Workspace, outline::Outline};
use crate::result_view::{Tab, status, workbench::command};
use crate::workspace::{FocusTarget, control};
use gpui::{Context, Div, Role, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::Project;

/// @brief 그림과 출처 안내를 같은 단면에서 함께 갱신한다.
struct Overlay
{
    outline: Rc<Outline>,
    caption: String,
}

/// @brief 원본 단면을 다시 읽을 때 이전 투영과 오류를 함께 폐기한다.
pub(super) struct Projection
{
    toggle: FocusTarget,
    scroll: ScrollHandle,
    result: Option<Result<Overlay, String>>,
}

impl Projection
{
    /// @brief 표본 번호 이동 뒤에서 투영을 켜고 끈다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            toggle: FocusTarget::new(76, window, cx),
            scroll: scroll.clone(),
            result: None,
        }
    }

    /// @brief 실행과 평면을 바꾼 후 자동으로 다른 도체를 그리지 않는다.
    pub(super) fn clear(&mut self)
    {
        self.result = None;
    }

    /// @brief 유효한 좌표와 원래 실행을 모두 확인한 뒤에만 그리기 대상으로 전달한다.
    pub(super) fn outline(&self) -> Option<Rc<Outline>>
    {
        self.result.as_ref()?.as_ref().ok().map(|overlay| overlay.outline.clone())
    }
}

impl FieldView
{
    /// @brief 계산했던 도체와 현재 단면의 높이를 분리해 안내한다.
    fn read_projection(&self, project: &Project, detail: &Value, image: &PlaneImage) -> Result<Overlay, String>
    {
        let (monitor, component) = self.components().nth(self.component)
            .ok_or("전계 성분을 다시 선택하세요.")?;
        let data = project.desktop_field_projection(&detail["source"], &detail["pin"], monitor, component,
            self.normal, self.plane).map_err(|error| error.to_string())?;
        let revision = data["revision_id"].as_str().and_then(|id| id.get(..8))
            .ok_or("투영할 기판의 입력 개정을 확인할 수 없습니다.")?;
        let height = data["sheet_z_mm"].as_f64().ok_or("도체의 기준 높이가 없습니다.")?;
        let count = data["sheets"].as_array().ok_or("상면 도체가 없습니다.")?.len();
        let outline = Rc::new(Outline::read(&data, image)?);
        let caption = format!("상면 투영 · 입력 개정 {revision} · 원본 도체 {count}개 · 상면 Z {height} mm\n실제 단면 교선이 아닙니다. 도체는 굵은 황색 선, 기판은 가는 남색 선입니다.");
        Ok(Overlay { outline, caption })
    }

    /// @brief 투영이 없는 단면에서도 최대점 이동은 제공하고 열지도 높이는 유지한다.
    pub(super) fn plane_controls(&self, image: &Rc<PlaneImage>, cx: &mut Context<Workspace>) -> Div
    {
        let controls = div().flex().flex_wrap().items_center().gap_2();
        let maximum = self.maximum_button(image, cx);
        if self.normal != 2 || image.u.len() < 2 || image.v.len() < 2
        {
            return controls.children(maximum);
        }
        let result = &self.projection.result;
        let enabled = matches!(result, Some(Ok(_)));
        let title = match result
        {
            Some(Ok(_)) => "기판 상면 투영 끄기",
            Some(Err(_)) => "기판 상면 투영 다시 확인",
            None => "기판 상면 투영 켜기",
        };
        let button = control("field-projection-toggle", title, 76).aria_expanded(result.is_some())
            .when(enabled, |button| button.bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)));
        let original = image.clone();
        let button = button.track_focus(&self.projection.toggle.handle());
        let button = command(button, cx, move |view, project|
        {
            let field = &mut view.field;
            if view.tab != Tab::Field || field.normal != 2
                || !field.image.as_ref().is_some_and(|image| Rc::ptr_eq(image, &original))
                || enabled != matches!(field.projection.result, Some(Ok(_)))
            {
                return None;
            }
            if enabled
            {
                field.projection.clear();
            }
            else
            {
                field.projection.result = Some(field.read_projection(project, &view.detail, &original));
            }
            field.projection.toggle.reveal_after_layout(&field.projection.scroll);
            Some(field.projection.toggle.handle())
        });
        let panel = div().w_full().min_w_0().flex().flex_col().gap_1()
            .child(controls.child(button).children(maximum));
        let panel = match result
        {
            Some(Ok(overlay)) => panel.child(status("field-projection-state", overlay.caption.clone())),
            Some(Err(error)) =>
            {
                let text = format!("{error} 전계 표본은 유지했습니다. 해석 당시 기판과 전계 원문을 확인하세요.");
                panel.child(div().id("field-projection-error").accessibility_id("field-projection-error")
                    .role(Role::Alert).aria_label(text.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                    .child(text))
            }
            None => panel,
        };
        self.projection.toggle.track_input(panel)
    }
}
