//! @brief 도체의 바뀐 값과 개정 근거를 읽기 전용 페이지로 표시한다.

use super::{Workspace, control, label, rows, section_title, text};
use crate::workspace::named_control;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use super::FocusTarget;
use serde_json::Value;

pub(super) struct View
{
    pub(super) page: Value,
    pub(super) heading: FocusTarget,
    selected: usize,
    offset: usize,
    previous: Vec<usize>,
}

impl View
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self {page:Value::Null,heading:FocusTarget::new(54, window, cx),
            selected:0,offset:0,previous:Vec::new()}
    }

    pub(super) fn selected(&self) -> Option<&Value>
    {
        rows(&self.page["rows"]).get(self.selected)
    }

    /// @brief 페이지에 있는 변경을 선택해 전후 원본과 명령을 읽는다.
    pub(super) fn render(&self, adoption: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let entries = rows(&self.page["rows"]);
        let heading = div().flex().flex_col().gap_2()
            .child(self.heading.track_section(div().id("geometry-history-heading").accessibility_id("geometry-history-heading")
                .role(Role::Group).aria_label("도체 변경 이력")
                .child(section_title("도체 변경 이력"))))
            .when_some(adoption["record_hash"].as_str(), |panel, hash| {
                panel.child(label("geometry-history-origin", format!("현재 보존 중인 최초 출처 채택 기록 {hash}")))
            })
            .when(entries.is_empty(), |panel| {
                panel.child(label("geometry-history-empty", "이 페이지에 도체가 바뀐 개정이 없습니다.".to_owned()))
            })
            .children(entries.iter().enumerate().map(|(index, change)| {
                let action = match change["action"].as_str()
                {
                    Some("added") => "도체 생성",
                    Some("removed") => "도체 제거",
                    _ => "도체 편집",
                };
                let current = self.selected == index;
                let title = format!("{action} · {}",text(&change["revision_id"]));
                named_control(format!("geometry-history-row-{index}"), title, 55 + index as isize)
                    .aria_selected(current).when(current, |row| row.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |workspace,_,_,cx| {
                        if let Some(view) = workspace.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut())
                        {
                            view.history.selected = index;
                            cx.notify();
                        }
                    }))
            }));
        heading.when_some(self.selected(), |panel, change| panel.child(details(change)))
            .when_some(self.page["boundary_revision_id"].as_str(), |panel, revision| {
                panel.child(label("geometry-history-unavailable",format!("보존 파일이 필요한 부모 개정 {revision}")))
            })
            .child(div().flex().flex_wrap().gap_2()
                .when(!self.previous.is_empty(), |bar| bar.child(control("geometry-history-prev","최근 개정 쪽",67)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.page_geometry_history(false,window,cx)))))
                .when(self.page["next_offset"].is_number(), |bar| bar.child(control("geometry-history-next","이전 개정 쪽",68)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.page_geometry_history(true,window,cx))))))
    }
}

/// @brief 선택 변경의 원래 필드와 편집 뒤 필드를 같은 순서로 표시한다.
fn details(change: &Value) -> Div
{
    div().flex().flex_col().gap_1().border_1().border_color(rgb(0xd0d8e3)).p_2()
        .child(label("geometry-history-before-revision",format!("변경 전 개정 {}",text(&change["parent_revision_id"]))))
        .child(label("geometry-history-after-revision",format!("변경 후 개정 {}",text(&change["revision_id"]))))
        .child(label("geometry-history-command",format!("명령 {} · {}",text(&change["command_type"]),text(&change["command_id"]))))
        .when_some(change["history_action"]["direction"].as_str(), |panel, direction| {
            let action = if direction == "undo" { "되돌리기" } else { "다시 실행" };
            panel.child(label("geometry-history-undo-redo",format!("{action} · 대상 명령 {}",text(&change["history_action"]["target_command_id"]))))
        })
        .children(rows(&change["fields"]).iter().filter_map(Value::as_str).map(|field| {
            div().flex().flex_col().gap_1().child(section_title(field.to_owned()))
                .child(label(format!("geometry-history-before-{field}"),format!("변경 전 · {}",value(&change["before"],field))))
                .child(label(format!("geometry-history-after-{field}"),format!("변경 후 · {}",value(&change["after"],field))))
        }))
}

fn value(row: &Value, field: &str) -> String
{
    row.get(field).map_or_else(|| "기록 없음".to_owned(), |value| {
        value.as_str().map_or_else(|| value.to_string(), str::to_owned)
    })
}

impl Workspace
{
    /// @brief 같은 도체와 현재 개정에 연결된 다음 이력 페이지를 연다.
    fn page_geometry_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.geometry_properties else
        {
            return;
        };
        let Some(view) = &mut editor.source else
        {
            return;
        };
        let history = &mut view.history;
        let offset = if older
        {
            history.page["next_offset"].as_u64().and_then(|value| usize::try_from(value).ok())
        }
        else
        {
            history.previous.last().copied()
        };
        let Some(offset) = offset else
        {
            return;
        };
        match self.project.desktop_geometry_history(view.revision, editor.geometry, offset)
        {
            Ok(page) =>
            {
                if older
                {
                    history.previous.push(history.offset);
                }
                else
                {
                    history.previous.pop();
                }
                history.offset = offset;
                history.selected = 0;
                history.page = page;
                if (older && history.page["next_offset"].is_null()) || (!older && history.previous.is_empty())
                {
                    history.heading.focus(window,cx);
                }
                view.notice = None;
            }
            Err(error) => view.notice = Some((error.to_string(), true)),
        }
        cx.notify();
    }
}
