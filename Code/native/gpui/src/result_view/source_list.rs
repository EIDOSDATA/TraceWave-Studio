//! @brief 현재·보존 개정과 완료 해석을 페이지별로 열고 선택한 행의 초점 위치를 추적한다.

use super::{PAGE_SIZE, Project, ResultView, Scope, Uuid, Workspace, array, control, section_title, status, workbench::invoke};
use crate::workspace::{FocusTarget, named_control, named_control_frame};
use gpui::{Context, Div, FocusHandle, FontWeight, ScrollHandle, Stateful, Window,
    div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 목록 범위와 각 행의 키보드 이동을 중앙 작업면에서 분리한다.
pub(super) struct SourceList
{
    pub(super) scroll: ScrollHandle,
    generation: Uuid,
    pub(super) change: FocusTarget,
    scopes: [FocusTarget; 3],
    back: FocusTarget,
    rows: [FocusTarget; PAGE_SIZE],
    previous: FocusTarget,
    next: FocusTarget,
}

impl SourceList
{
    /// @brief 결과 원본 목록은 중앙 차트 스크롤과 별도로 이동한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            change: FocusTarget::new(20, window, cx),
            scopes: std::array::from_fn(|index| FocusTarget::new(21 + index as isize, window, cx)),
            back: FocusTarget::new(24, window, cx),
            rows: std::array::from_fn(|index| FocusTarget::new(25 + index as isize, window, cx)),
            previous: FocusTarget::new(31, window, cx),
            next: FocusTarget::new(32, window, cx),
            scroll: ScrollHandle::new(),
        }
    }

    /// @brief 같은 페이지에 다시 와도 지난 조회의 행과 페이지 이동 요청은 만료한다.
    pub(super) fn renew(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 현재 목록에서 렌더링한 조작만 실행하고 기존 행의 키보드 초점과 스크롤은 유지한다.
    fn command(
        &self, target: &FocusTarget, button: Stateful<Div>, cx: &mut Context<Workspace>,
        action: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
    ) -> Div
    {
        let generation = self.generation;
        let focus = target.handle();
        let button = invoke(button, cx, move |workspace, window, cx|
        {
            let Some((view, _)) = workspace.visible_results() else
            {
                return;
            };
            if generation != view.source_list.generation || !focus.is_rendered(window)
            {
                return;
            }
            if let Some(destination) = workspace.update_results(&action).flatten()
            {
                // 원본 누락으로 목록 높이가 바뀌어도 같은 행에는 초점 진입 이벤트가 다시 오지 않는다.
                if destination == focus && let Some((view, _)) = workspace.visible_results()
                {
                    let list = &view.source_list;
                    if let Some(item) = list.rows.iter().chain(&list.scopes).find(|item| item.handle() == destination)
                    {
                        item.reveal_after_layout(&workspace.scroll);
                    }
                }
                destination.focus(window, cx);
            }
            cx.notify();
        });
        target.track_in_panel(button, &self.scroll)
    }
}

/// @brief 선택한 원본이 다른 페이지에 있으면 현재 페이지에서 실제로 열 수 있는 첫 행을 찾는다.
fn visible_source(items: &[Value], current: &Value) -> Option<usize>
{
    items.iter().position(|row| row["has_dataset"] == true && row["source"] == *current)
        .or_else(|| items.iter().position(|row| row["has_dataset"] == true || row["revision_label"].is_string()))
}

/// @brief 실행 가능한 버튼에 선택 여부를 넣을 때도 Windows의 실행 동작을 유지한다.
fn selected(button: Stateful<Div>, title: &str, active: bool) -> Stateful<Div>
{
    button.text_sm().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
        .when(active, |button| button.bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3))
            .font_weight(FontWeight::SEMIBOLD).aria_label(format!("{title} · 선택됨")))
        .focus(|style| style.border_color(rgb(0x123f80)))
}

/// @brief 완료 해석은 코어가 준 짧은 이름과 개정으로 찾고 전체 설명은 접근성 이름과 속성에 유지한다.
fn source_row(id: String, title: &str, item: &Value, order: isize) -> Stateful<Div>
{
    if item["source"]["kind"] == "solver"
        && let Some(name) = item["short_label"].as_str().filter(|name| !name.is_empty())
        && let Some(revision) = item["source_revision_id"].as_str().and_then(|value| value.get(..8))
    {
        return named_control_frame(id, title.to_owned(), order).flex().flex_col()
            .child(name.to_owned())
            .child(div().text_xs().text_color(rgb(0x455b76)).child(format!("개정 {revision}")));
    }
    named_control(id, title.to_owned(), order)
}

impl ResultView
{
    pub(super) fn source_focus(&self) -> FocusHandle
    {
        visible_source(array(&self.page["items"]), &self.displayed_detail()["source"])
            .and_then(|index| self.source_list.rows.get(index))
            .unwrap_or(&self.source_list.scopes[0]).handle()
    }

    /// @brief 원본의 개정과 스냅샷 식별자를 함께 넘기며 복소 자료가 없는 행은 선택하지 않는다.
    pub(super) fn sources(&self, compact: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let list = &self.source_list;
        let active = match self.scope
        {
            Scope::Archived { .. } => Scope::Revisions,
            scope => scope,
        };
        let choices = [("results-current", "현재 개정", Scope::Current),
            ("results-revisions", "보존 개정", Scope::Revisions),
            ("results-solver", "완료 해석", Scope::Solver)];
        let scopes = choices.into_iter().enumerate().map(|(index, (id, title, scope))|
        {
            let button = selected(control(id, title, 21 + index as isize), title, scope == active);
            list.command(&list.scopes[index], button, cx, move |view, project|
            {
                view.open_scope(project, scope);
                Some(view.source_list.scopes[index].handle())
            })
        });
        // 공개 자동화 ID는 유지하고 접근성 트리의 내부 경로만 조회마다 구분한다.
        let header = div().flex().gap_2()
            .when(compact, |bar| bar.flex_wrap().items_center().gap_1())
            .when(!compact, |bar| bar.flex_col())
            .child(section_title("결과 원본").text_sm().font_weight(FontWeight::SEMIBOLD)
                .px_2().py_2().bg(rgb(0xf4f7fb)).when(compact, |label| label.py_1()))
            .child(div().flex().flex_wrap().gap_1().children(scopes));
        let mut panel = div().id(format!("result-source-list-{}", list.generation)).flex_none().flex().flex_col().gap_2()
            .when(self.docked(), |panel| panel.w_full().p_2().text_sm())
            .when(compact, |panel| panel.py_1().gap_1())
            .when(!self.docked(), |panel| panel.w(px(326.)))
            .child(header);
        if matches!(self.scope, Scope::Archived { .. })
        {
            let back = control("results-back-revisions", "보존 개정으로 돌아가기", 24);
            panel = panel.child(list.command(&list.back, back, cx, |view, project|
            {
                view.open_scope(project, Scope::Revisions);
                Some(view.source_list.scopes[1].handle())
            }));
        }
        let rows = array(&self.page["items"]);
        for (index, (item, target)) in rows.iter().zip(&list.rows).enumerate()
        {
            let id = format!("result-source-{index}");
            let order = 25 + index as isize;
            if let Some(name) = item["revision_label"].as_str()
            {
                if let (Ok(revision), Ok(snapshot)) = (
                    serde_json::from_value(item["revision_id"].clone()), serde_json::from_value(item["snapshot_id"].clone()),
                )
                {
                    let kind = if item["snapshot_id"].is_null()
                    {
                        "저장 개정"
                    }
                    else
                    {
                        "보존 스냅샷"
                    };
                    let description = item["description"].as_str().unwrap_or_default();
                    let title = [name, kind, description].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
                    let button = named_control(id, title, order).text_sm();
                    panel = panel.child(list.command(target, button, cx, move |view, project|
                    {
                        view.open_scope(project, Scope::Archived { revision, snapshot });
                        Some(view.source_list.back.handle())
                    }));
                }
                continue;
            }
            let title = item["label"].as_str().unwrap_or("결과");
            if item["has_dataset"] != true
            {
                panel = panel.child(status(id, format!("{title} · 복소 자료 미기록")));
                continue;
            }
            let source = item["source"].clone();
            let active = source == self.displayed_detail()["source"];
            let button = match self.origins.row(&source)
            {
                Some(Ok(origin)) =>
                {
                    let stage = super::rf::stage(origin);
                    let kind = super::rf::kind(origin);
                    let name = format!("{kind} · {stage} · {title} · 실행 ID {}", origin.run);
                    let row = named_control_frame(id, name.clone(), order).flex().flex_col()
                        .child(stage)
                        .child(div().text_xs().text_color(rgb(0x455b76))
                            .child(format!("{kind} · {:.8}", origin.run.simple().to_string())));
                    selected(row, &name, active)
                }
                Some(Err(error)) =>
                {
                    let run = source["artifact_id"].as_str().unwrap_or_default();
                    let name = format!("출처 확인 불가 · {title} · 실행 ID {run} · 다시 확인 · {error}");
                    let row = named_control_frame(id, name.clone(), order).flex().flex_col()
                        .child(div().text_color(rgb(0x91251e)).child("출처 확인 불가"))
                        .child(div().text_xs().text_color(rgb(0x455b76)).child(format!("실행 {run:.8} · 재확인")));
                    selected(row, &name, false)
                }
                None => selected(source_row(id, title, item, order), title, active),
            };
            panel = panel.child(list.command(target, button, cx, move |view, project|
            {
                view.select(project, source.clone());
                view.chart_handle().or_else(|| Some(view.source_list.rows[index].handle()))
            }));
        }
        if self.page.is_null()
        {
            return panel;
        }
        if rows.is_empty()
        {
            return panel.child(status("results-count", "이 목록에 저장된 결과가 없습니다.".to_owned()));
        }
        let offset = self.page["offset"].as_u64().unwrap_or(0) as usize;
        let count = self.page["total"].as_u64().unwrap_or(0);
        panel.child(status("results-count", format!("{}~{}번 · 총 {count}건", offset + 1, offset + rows.len())))
            .child(self.source_pages(offset, cx))
    }

    /// @brief 목록이 바뀌면 사라진 페이지 버튼 대신 반대 방향의 버튼에 초점을 복구한다.
    fn source_pages(&self, offset: usize, cx: &mut Context<Workspace>) -> Div
    {
        let list = &self.source_list;
        let mut row = div().flex().flex_wrap().gap_1();
        if offset > 0
        {
            let previous = control("results-list-prev", "이전 목록", 31);
            row = row.child(list.command(&list.previous, previous, cx, move |view, project|
            {
                view.read_list(project, offset.saturating_sub(PAGE_SIZE), view.page["catalog_hash"].clone());
                (view.page["offset"] == 0).then(|| view.source_list.next.handle())
            }));
        }
        if let Some(next) = self.page["next_offset"].as_u64()
        {
            let button = control("results-list-next", "다음 목록", 32);
            row = row.child(list.command(&list.next, button, cx, move |view, project|
            {
                view.read_list(project, next as usize, view.page["catalog_hash"].clone());
                view.page["next_offset"].is_null().then(|| view.source_list.previous.handle())
            }));
        }
        row
    }
}

#[cfg(test)]
mod tests
{
    use super::visible_source;
    use serde_json::{Value, json};

    /// @brief 미기록 항목과 다른 페이지에서 보이지 않는 선택을 건너뛴다.
    #[test]
    fn source_focus_uses_visible_selectable_rows()
    {
        let rows = [json!({"has_dataset":false}), json!({"has_dataset":true,"source":{"id":"a"}}),
            json!({"has_dataset":true,"source":{"id":"b"}})];
        assert_eq!(visible_source(&rows, &json!({"id":"b"})), Some(2));
        assert_eq!(visible_source(&rows, &json!({"id":"c"})), Some(1));
        assert_eq!(visible_source(&rows[..1], &Value::Null), None);
        assert_eq!(visible_source(&[json!({"revision_label":"보존"})], &Value::Null), Some(0));
    }
}
