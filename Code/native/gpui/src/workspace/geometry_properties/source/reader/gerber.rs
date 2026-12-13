//! @brief 파일에서 읽은 실제 Gerber를 줄 번호로 탐색하며 보존한 인용 위치로 바로 이동한다.

use super::*;
use crate::workspace::named_control;

const PAGE: usize = 12;

/// @brief 1부터 시작하는 원문 번호와 0부터 시작하는 표시 시작 위치를 구분한다.
pub(super) fn preview(source: &str, file: &Document, evidence: &Value, cx: &mut Context<Workspace>) -> Div
{
    let total = source.lines().count();
    let first = file.first;
    let end = (first + PAGE).min(total);
    let member = rows(&evidence["members"]).iter().find(|entry| entry["role"] == file.role);
    let spans = member.map_or(&[][..], |item| rows(&item["spans"]));
    let range = format!("원문 {}~{end}줄 · 총 {total}줄", first + 1);
    let actions = div().flex().flex_wrap().gap_1().items_center()
        .child(label("geometry-source-lines", range))
        .when(first > 0, |bar| bar.child(jump("geometry-source-prev".into(), "이전 줄".into(),
            first.saturating_sub(PAGE), 60, cx)))
        .when(end < total, |bar| bar.child(jump("geometry-source-next".into(), "다음 줄".into(), end, 61, cx)))
        .children(spans.iter().enumerate().filter_map(|(i, span)|
        {
            let n = usize::try_from(span["start"].as_u64()?).ok()?;
            Some(jump(format!("geometry-source-span-{i}"), format!("인용 {n}줄"), n.checked_sub(1)?, 62 + i as isize, cx))
        }));
    div().min_w_0().flex().flex_col().gap_1().child(actions)
        .children(source.lines().enumerate().skip(first).take(PAGE).map(|(index, line)|
        {
            let n = index + 1;
            label(format!("geometry-source-line-{n}"), format!("{n}   {line}"))
                .min_w_0().bg(rgb(if index % 2 == 0 { 0xf4f7fb } else { 0xffffff })).px_2()
        }))
}

/// @brief 페이지를 넘긴 뒤 표시 영역에서 사라지는 단추 대신 조회 제목에 초점을 돌린다.
fn jump(id: String, title: String, first: usize, order: isize, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    named_control(id, title, order).on_click(cx.listener(move |workspace, _, window, cx|
    {
        let Some(view) = workspace.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut())
            .filter(|view| !view.reader.failed && view.picking.is_none()) else
        {
            return;
        };
        if let Some(file) = &mut view.reader.current
            && file.review["gerber"].as_str().is_some_and(|text| first < text.lines().count())
        {
            file.first = first;
            view.reader.focus.focus(window, cx);
            cx.notify();
        }
    }))
}
