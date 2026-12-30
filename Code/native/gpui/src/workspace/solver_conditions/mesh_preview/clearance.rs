//! @brief 계산 사례의 물체 사이 최단 거리와 그 경로가 지난 실제 격자 셀을 표시한다.

use super::{MeshPreview, Workspace, label, named_control, rows, section_title, shown, table_with_spans, text};
use gpui::{Context, Div, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 공개 미리보기의 탐색 범위와 개별 간극 검토를 읽기 전용으로 제공한다.
pub(super) fn render(request: Uuid, report: &Value, selected: Option<usize>, cx: &mut Context<Workspace>) -> Div
{
    let gaps = rows(&report["clearances"]);
    let pane = div().flex().flex_col().gap_2().child(section_title("물체 사이의 간극"))
        .child(label("solver-clearance-summary", format!("검색 반경 {0} · 전체 {2}쌍 중 {1}쌍 확인 · 간극 {4}개 중 {3}개 표시",
            shown(&report["search_radius_mm"], "mm"), shown(&report["pair_evaluated"], ""),
            shown(&report["pair_total"], ""), gaps.len(), shown(&report["clearance_total"], ""))));
    if gaps.is_empty()
    {
        return pane.child(label("solver-clearance-empty", "이 검색에서 표시할 간극이 없습니다.".to_owned()));
    }
    let choices = gaps.iter().enumerate().map(|(index, gap)| {
        let title = format!("{} ↔ {} · {}", text(&gap["object_names"][0]), text(&gap["object_names"][1]),
            shown(&gap["distance_mm"], "mm"));
        let active = selected == Some(index);
        named_control(format!("solver-clearance-pair-{index}"), title, 100 + index as isize)
            .aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
            .on_click(cx.listener(move |view, _, _, cx| view.select_solver_clearance(request, index, cx)))
    });
    pane.child(div().flex().flex_wrap().gap_2().children(choices))
        .when_some(selected.and_then(|index| gaps.get(index)), |pane, gap| pane.child(detail(gap)))
}

/// @brief 두 물체의 원본과 최단 구간 양 끝점, 통과 셀 순서를 함께 보여 준다.
fn detail(gap: &Value) -> Div
{
    let same_height = gap["cells_xy"].is_array();
    let heights = [&gap["z_mm"], if same_height { &gap["z_mm"] } else { &gap["other_z_mm"] }];
    let data = heights.into_iter().enumerate().map(|(index, height)| {
        let point = &gap["points_mm"][index];
        let name = format!("{} · {}", text(&gap["object_names"][index]), text(&gap["object_ids"][index]));
        (format!("solver-clearance-endpoint-{index}"), vec![name, shown(&point[0], "mm"), shown(&point[1], "mm"), shown(height, "mm")])
    }).collect();
    let pane = div().flex().flex_col().gap_1()
        .child(table_with_spans("solver-clearance-endpoints", "최단 간극의 두 끝점", &["원본 물체", "X", "Y", "Z"],
            &[5, 2, 2, 1], data));
    let (coordinates, cells) = if same_height { ("X, Y", &gap["cells_xy"]) } else { ("X, Y, Z", &gap["cells_xyz"]) };
    if let Some(cells) = cells.as_array()
    {
        return pane.child(label("solver-clearance-cell-total", format!("통과 셀 {}개 · ({coordinates}) 인덱스 · 0부터 시작", cells.len())))
            .child(div().flex().flex_wrap().gap_2().children(cells.iter().enumerate().map(|(index, cell)| {
                let index_text = rows(cell).iter().map(|value| shown(value, "")).collect::<Vec<_>>().join(", ");
                label(format!("solver-clearance-cell-{index}"), format!("({index_text})"))
            })));
    }
    pane
}

impl Workspace
{
    fn select_solver_clearance(&mut self, source: Uuid, index: usize, cx: &mut Context<Self>)
    {
        if let Some(MeshPreview::Ready { gap, .. }) = self.current_solver_mesh(source)
        {
            *gap = Some(index);
            cx.notify();
        }
    }
}
