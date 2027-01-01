//! @brief 선·원호의 스냅과 끝점 이동 좌표를 표식 반대편에 표시한다.

use super::Workspace;
use crate::board_scene::{Anchor, Drawing, PickedPoint};
use gpui::{Bounds, Div, FontWeight, Pixels, Point, Role, Stateful, div, prelude::*, px, rgb};
use tracewave_core::LengthDisplayUnit;

/// @brief 낮은 도면은 표식의 외곽선 10 DIP와 간격 4 DIP를 남기고 더 넓은 쪽에 둔다.
fn side_panel(bounds: Bounds<Pixels>, marker: Point<Pixels>) -> Option<(bool, Pixels)>
{
    if bounds.size.height >= px(240.)
    {
        return None;
    }
    let left = marker.x >= bounds.center().x;
    let room = if left { marker.x - bounds.left() } else { bounds.right() - marker.x };
    Some((left, (room - px(18.)).min(px(220.)).max(px(0.))))
}

/// @brief 같은 자리에 있는 도형은 구속 검토와 같은 순번과 시작·끝으로 구분한다.
fn short_target(drawing: &Drawing, pick: PickedPoint, include_name: bool) -> String
{
    let (id, kind) = match pick.anchor
    {
        Some(Anchor::Endpoint { id, end }) => (id, end.label()),
        Some(Anchor::Midpoint { id }) => (id, "중점"),
        Some(Anchor::ArcCenter { id }) => (id, "중심"),
        Some(Anchor::Intersection { .. }) => return "교차점".into(),
        Some(Anchor::Grid) => return "격자".into(),
        None => return "자유 위치".into(),
    };
    let Some(index) = drawing.entity_number(id) else { return kind.into() };
    if include_name && let Some(name) = drawing.name(id).filter(|name| name.chars().count() <= 7)
    {
        return format!("{index}번 · {name} {kind}");
    }
    format!("{index}번 {kind}")
}

impl Workspace
{
    /// @brief 짧은 도면에서는 축마다 한 줄을 쓰고, 넓은 도면에서는 전체 안내를 위아래로 옮긴다.
    pub(in crate::workspace) fn board_feedback(&self, unit: LengthDisplayUnit) -> Option<Stateful<Div>>
    {
        let drag = self.board_edit.drag.as_ref();
        let (id, pick, mut text, action, compact) = if let Some(drag) = drag
        {
            let (point, help, short) = match drag.preview
            {
                Some(preview) if !preview.changes_geometry() =>
                    (preview.description(unit), "원래 위치 · 놓아도 변경 없음", "변경 없음"),
                Some(preview) if drag.intentional_at(drag.position) =>
                    (preview.description(unit), "도면 안에서 놓아 적용", "놓아 적용"),
                Some(preview) => (preview.description(unit), "조금 더 이동한 뒤 놓아 적용", "더 이동"),
                None => ("이동할 위치를 지정하십시오.".to_owned(), "놓아도 변경 없음", "변경 없음"),
            };
            let text = format!("{} 이동 · {point}", drag.end.label());
            ("board-endpoint-status", drag.preview.map(|p| p.cursor), text, format!("{help} · Esc 취소"), format!("{short} · Esc 취소"))
        }
        else
        {
            let pick = self.geometry_draft.as_ref()?.snapped_cursor()?;
            ("board-snap-status", Some(pick), pick.description(unit), "클릭으로 점 지정".into(), "클릭으로 점 지정".into())
        };
        let bounds = self.board_bounds.get()?;
        let marker = match pick
        {
            Some(pick) => self.viewport.projection(&self.drawing, bounds).apply(pick.position),
            None => drag?.position,
        };
        let hint = pick.and_then(PickedPoint::cycle_hint);
        let target = pick.map(|point| short_target(&self.drawing, point, drag.is_none()));
        if hint.is_some() && let Some(target) = &target
            && matches!(pick.and_then(|point| point.anchor), Some(Anchor::Endpoint { .. } | Anchor::Midpoint { .. } | Anchor::ArcCenter { .. }))
        {
            text.push_str(&format!(" · {target}"));
        }
        let help = format!("{action} · 전기 연결 미평가");
        let spoken = match &hint
        {
            Some(keys) => format!("{text} · {keys} · {help}"),
            None => format!("{text} · {help}"),
        };
        let panel = div().id(id).accessibility_id(id).role(Role::Status).aria_label(spoken)
            .absolute().text_color(rgb(0x104c95)).bg(rgb(0xe9f2ff))
            .border_1().border_color(rgb(0xa8c7ee)).rounded(px(3.));
        if let Some((left, width)) = side_panel(bounds, marker)
        {
            let mut title = target.unwrap_or_else(|| "위치 지정".to_owned());
            if let Some(drag) = drag
            {
                title = format!("{} 이동 · {title}", drag.end.label());
            }
            return Some(panel.w(width).top(px(2.)).px(px(5.)).py(px(2.))
                .when(left, |row| row.left(px(4.))).when(!left, |row| row.right(px(4.)))
                .text_size(px(12.)).line_height(px(15.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .children(pick.into_iter().flat_map(|point| point.axis_labels(unit)).map(|value| div().child(value)))
                .when_some(pick.and_then(PickedPoint::compact_hint), |row, keys| row.child(div().font_weight(FontWeight::SEMIBOLD).child(keys)))
                .child(div().text_color(rgb(0x20344c)).child(compact))
                .child(div().text_color(rgb(0x20344c)).child("전기 연결 미평가")));
        }
        let top = marker.y >= bounds.center().y;
        Some(panel.left_2().right_2().when(top, |row| row.top_2()).when(!top, |row| row.bottom_2())
            .text_size(px(13.)).line_height(px(18.)).px_2().py_1()
            .child(div().child(text))
            .when_some(hint, |row, keys| row.child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(keys)))
            .child(div().text_size(px(12.)).text_color(rgb(0x20344c)).child(help)))
    }
}

#[cfg(test)]
mod tests
{
    use super::side_panel;
    use gpui::{Bounds, point, px, size};

    /// @brief 125% 작은 창에서 도면 가운데와 양 끝의 표식이 안내와 겹치지 않는다.
    #[test]
    fn short_board_leaves_marker_clear_on_both_sides()
    {
        let bounds = Bounds::new(point(px(120.), px(98.)), size(px(392.), px(112.)));
        for x in [120., 315., 316., 342., 512.]
        {
            let (left, width) = side_panel(bounds, point(px(x), px(154.))).unwrap();
            assert!(width >= px(178.));
            let reach = width + px(4.);
            assert!(if left { bounds.left() + reach <= px(x - 14.) } else { bounds.right() - reach >= px(x + 14.) });
        }
        let tall = Bounds::new(bounds.origin, size(px(1038.), px(518.)));
        assert!(side_panel(tall, tall.center()).is_none());
    }
}
