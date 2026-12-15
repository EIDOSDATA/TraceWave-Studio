//! @brief 열지도의 현재 표시 영역에서 색 눈금의 상한에 해당하는 원본 표본을 찾는다.

use super::{FieldView, PlaneImage, Workspace};
use crate::result_view::{ResultView, Tab, workbench::command};
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, prelude::*};
use std::rc::Rc;

/// @brief 영역을 다시 읽거나 다른 결과로 이동한 뒤 도착한 명령은 새 단면에 적용하지 않는다.
pub(super) fn select(view: &mut ResultView, original: &Rc<PlaneImage>) -> Option<FocusHandle>
{
    let field = &mut view.field;
    if view.tab != Tab::Field || !Rc::ptr_eq(field.image.as_ref()?, original)
    {
        return None;
    }
    field.set_marker(original.peak?.index);
    Some(field.chart_focus.handle())
}

impl FieldView
{
    /// @brief 표시 번호로 목표를 미리 알리고 전체 단면과 일부 영역의 최대점을 구별한다.
    pub(super) fn maximum_button(&self, image: &Rc<PlaneImage>, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let index = image.peak?.index + 1;
        let scope = if image.is_subset()
        {
            "표시 영역"
        }
        else
        {
            "전체 단면"
        };
        let title = format!("{scope} 최대점 {index}번으로 이동");
        let button = named_control("field-maximum", format!("최대점 {index}번 · M"), 77)
            .aria_label(title.clone());
        let button = crate::tool_icons::hint(button, &title,
            "현재 열지도에서 크기가 가장 큰 첫 표본으로 이동합니다. 입력 중인 범위는 적용하지 않습니다.",
            Some("M".to_owned()));
        let original = image.clone();
        Some(self.maximum_focus.track(command(button, cx, move |view, _| select(view, &original))))
    }
}
