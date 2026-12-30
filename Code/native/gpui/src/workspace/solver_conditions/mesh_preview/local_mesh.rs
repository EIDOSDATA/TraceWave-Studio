//! @brief 실제 격자에서 적용된 국부 규칙과 우선순위로 제외된 구간을 표시한다.

use super::{AXES, MeshPreview, Workspace, label, named_control, rows, section_title, shown, table_with_spans, text};
use gpui::{Context, Div, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 계산에 포함된 물체 이름과 규칙의 원래 식별자를 사용해 확인할 규칙을 고른다.
pub(super) fn render(request: Uuid, rules: &[Value], model: &Value, selected: Option<usize>, cx: &mut Context<Workspace>) -> Div
{
    let choices = rules.iter().enumerate().map(|(index, rule)| {
        let target = identity(rule, rows(model));
        let title = format!("{target} · 우선순위 {}", shown(&rule["priority"], ""));
        let identity = rule["object_id"].as_str().map_or_else(|| title.clone(), |id| format!("{title} · {id}"));
        let active = selected == Some(index);
        named_control(format!("solver-mesh-local-rule-{index}"), title, 80 + index as isize)
            .aria_label(identity).aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
            .on_click(cx.listener(move |view, _, _, cx| view.select_mesh_local_rule(request, index, cx)))
    });
    div().flex().flex_col().gap_2().child(section_title("국부 격자 계산 결과"))
        .child(div().flex().flex_wrap().gap_2().children(choices))
        .when_some(selected.and_then(|index| rules.get(index)), |pane, rule| pane.child(detail(rule)))
}

fn identity(rule: &Value, model: &[Value]) -> String
{
    if let Some(name) = rule["name"].as_str()
    {
        return name.to_owned();
    }
    let id = &rule["object_id"];
    let name = model.iter().find(|entry| entry["id"] == *id).map_or_else(|| text(id), |entry| text(&entry["name"]));
    format!("급전 {name}")
}

/// @brief 선택한 규칙이 실제 격자에서 적용되거나 다른 규칙에 밀린 구간을 원래 축 순서로 읽는다.
fn detail(rule: &Value) -> Div
{
    let data = AXES.iter().flat_map(|(axis, name)| {
        let axis_data = &rule["axes"][axis];
        rows(&axis_data["segments"]).iter().enumerate().map(move |(index, segment)| {
            let bounds = &segment["bounds_mm"];
            let interval = format!("{}~{}", shown(&bounds[0], ""), shown(&bounds[1], ""));
            let status = match segment["applied"].as_bool()
            {
                Some(true) => "적용",
                Some(false) => "우선순위로 제외",
                None => "미정",
            };
            (format!("solver-mesh-local-segment-{axis}-{index}"), vec![
                (*name).to_owned(), interval, shown(&axis_data["target_cell_mm"], ""),
                shown(&segment["max_cell_mm"], ""), shown(&segment["cells"], ""), status.to_owned(),
            ])
        })
    }).collect::<Vec<_>>();
    let pane = div().flex().flex_col().gap_1();
    if data.is_empty()
    {
        return pane.child(label("solver-mesh-local-empty", "표시할 계산 구간이 없습니다.".to_owned()));
    }
    pane.child(table_with_spans("solver-mesh-local-segments", "국부 규칙의 계산 구간",
        &["축", "실제 구간 (mm)", "목표 폭 (mm)", "실제 최대 폭 (mm)", "셀 수", "적용 상태"], &[1, 4, 2, 3, 1, 2], data))
}

impl Workspace
{
    fn select_mesh_local_rule(&mut self, source: Uuid, index: usize, cx: &mut Context<Self>)
    {
        if let Some(MeshPreview::Ready { rule, .. }) = self.current_solver_mesh(source)
        {
            *rule = Some(index);
            cx.notify();
        }
    }
}
