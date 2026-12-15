//! @brief 대조한 Gerber에서 인용한 구간을 표시하고 현재 원문의 줄로만 이동한다.

use super::{position::Lines, *};
use crate::workspace::named_control;

/// @brief 줄 번호는 원문 기준으로 유지하며 인용한 부분을 선과 글자로 구분한다.
pub(super) fn preview(
    source: &str, lines: Lines, spans: &[Value], frame: Frame, navigation: &Navigation, cx: &mut Context<Workspace>,
) -> Div
{
    let actions = div().flex().flex_wrap().gap_1().items_center()
        .when(lines.first > 0, |bar|
        {
            bar.child(navigation.previous.track(jump(frame, "geometry-source-prev".into(), "이전 줄".into(), lines.previous(), 60, cx)))
        })
        .when(lines.end < lines.total, |bar|
        {
            bar.child(navigation.next.track(jump(frame, "geometry-source-next".into(), "다음 줄".into(), lines.end, 61, cx)))
        })
        .children(spans.iter().enumerate().filter_map(|(i, span)|
        {
            let n = usize::try_from(span["start"].as_u64()?).ok()?;
            let first = n.checked_sub(1)?;
            let title = format!("인용 {n}줄");
            let button = jump(frame, format!("geometry-source-span-{i}"), title.clone(), first, FIRST_CITATION + i as isize, cx);
            Some(navigation.citations[i].track(button.when(first == lines.first, |item|
            {
                item.aria_label(format!("{title} · 선택됨")).bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce))
            })))
        }));
    div().min_w_0().flex().flex_col().gap_1().child(actions)
        .children(source.lines().enumerate().take(lines.end).skip(lines.first).map(|(index, line)|
        {
            let n = index + 1;
            let cited = spans.iter().any(|span|
            {
                span["start"].as_u64().and_then(|start| (n as u64).checked_sub(start))
                    .is_some_and(|offset| offset < rows(&span["lines"]).len() as u64)
            });
            div().flex().items_center().min_w_0().border_l_2().px_2()
                .bg(rgb(if index % 2 == 0 { 0xf4f7fb } else { 0xffffff })).border_color(rgb(0xd5deea))
                .when(cited, |row| row.border_color(rgb(0x1464ce)).bg(rgb(0xeaf3ff)))
                .child(label(format!("geometry-source-line-{n}"), format!("{n}   {line}")).min_w_0().flex_1())
                .when(cited, |row| row.child(label(format!("geometry-source-cited-{n}"), "인용".into())
                    .text_color(rgb(0x125ca5))))
        }))
}

/// @brief 줄을 전환할 때 기존 단추가 사라지는 경우에도 새 구간의 제목에 초점을 둔다.
fn jump(frame: Frame, id: String, title: String, first: usize, order: isize, cx: &mut Context<Workspace>)
    -> gpui::Stateful<Div>
{
    frame.bind(named_control(id, title, order), cx, move |workspace, window, cx|
    {
        if let Some(view) = workspace.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut())
            && view.page == Page::Values && view.reader.failure.is_none()
            && let Some(file) = &mut view.reader.current
            && file.seek(first)
        {
            view.frame = Frame::new();
            view.notice = None;
            view.reader.focus.focus(window, cx);
            cx.notify();
        }
    })
}
