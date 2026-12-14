//! @brief 실행별 전기장과 자기장에 실제로 기록한 성분만 선택할 수 있게 한다.

use super::{ComparisonView, LABELS, Workspace, control, readings, sample, status, timeline};
use crate::workspace::named_control;
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use uuid::Uuid;

impl ComparisonView
{
    /// @brief 방사 단면과 독립적으로 확인한 공통 주파수와 실행별 기록 상태를 한곳에 둔다.
    pub(in crate::result_view::comparison::installation) fn field_panel(&self, controls: Div,
        cx: &mut Context<Workspace>) -> Div
    {
        let fields = &self.installation.fields;
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2();
        if let Some(error) = &fields.error
        {
            let retry = control("installation-field-retry", "필드 다시 읽기", 49);
            let retry = self.page_command(retry, cx, |view, project|
            {
                let comparison = &mut view.comparison;
                comparison.pages.generation = Uuid::new_v4();
                let state = &mut comparison.installation;
                Some(state.reload_fields(project).unwrap_or_else(|| state.tabs[4].handle()))
            });
            let message = format!("두 실행의 원본을 확인한 뒤 다시 읽으세요. {error}");
            let alert = div().id("installation-field-error").accessibility_id("installation-field-error")
                .role(Role::Alert).aria_label(message.clone()).p_2().bg(rgb(0xffefed))
                .text_color(rgb(0x91251e)).child(message);
            return panel.child(alert).child(fields.retry.track_section(retry));
        }
        let Some(pair) = fields.pair.as_ref() else
        {
            return panel;
        };
        let frequency = match (fields.hz, fields.index())
        {
            (Some(hz), Some(index)) => format!("{} · {}번 · 총 {}개",
                readings::frequency_label(hz), index + 1, fields.frequencies.len()),
            _ => "두 실행에 공통으로 기록한 방사 또는 내부 필드 주파수가 없습니다.".to_owned(),
        };
        let mut panel = panel.child(controls.child(status("installation-frequency", frequency)));
        let mut enabled = 0;
        for (side, name) in ["A", "B"].into_iter().enumerate()
        {
            let record = &pair[side];
            let mut group = div().w_full().min_w_0().flex().flex_col().gap_1().p_2()
                .border_1().border_color(rgb(0xd0d8e3));
            for (kind, (title, monitor)) in [("전기장", "probe_electric"), ("자기장", "probe_magnetic")]
                .into_iter().enumerate()
            {
                let id = format!("installation-field-{name}-{kind}");
                let mut row = div().flex().items_center().flex_wrap().gap_2()
                    .child(status(id.clone(), format!("{name} · {title}")).text_color(rgb(0x20344c)));
                let before = enabled;
                for number in kind * 3..kind * 3 + 3
                {
                    let label = LABELS[number];
                    if fields.hz.and_then(|hz| timeline::component(record, hz, label)).is_none()
                    {
                        continue;
                    }
                    let index = side * LABELS.len() + number;
                    let active = fields.selected == Some(index) && fields.sample.is_some();
                    let selected = if active
                    {
                        " · 선택됨"
                    }
                    else
                    {
                        ""
                    };
                    let button = named_control(format!("installation-field-{name}-{label}"), label, 49 + index as isize)
                        .aria_label(format!("{name} · {title} {label}{selected}"))
                        .when(active, |button| button.bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)));
                    let action = self.page_command(button, cx, move |view, project|
                    {
                        let comparison = &mut view.comparison;
                        comparison.pages.generation = Uuid::new_v4();
                        let state = &mut comparison.installation;
                        let report = state.report.as_ref()?.as_ref().ok()?;
                        let fields = &mut state.fields;
                        fields.selected = Some(index);
                        Some(fields.read_sample(report, project).unwrap_or_else(|| fields.buttons[index].handle()))
                    });
                    row = row.child(fields.buttons[index].track_section(action));
                    enabled += 1;
                }
                if enabled == before
                {
                    let note = timeline::other_frequency(record, monitor).map_or_else(
                        || "미기록".to_owned(), |hz| format!("{}에만 기록", readings::frequency_label(hz)));
                    row = row.child(status(format!("{id}-missing"), note));
                }
                group = group.child(row);
            }
            panel = panel.child(group);
        }
        if let (Some(page), Some(index), Some(hz)) = (&fields.sample, fields.selected, fields.hz)
        {
            let name = ["A", "B"][index / LABELS.len()];
            return panel.child(sample::panel(name, LABELS[index % LABELS.len()], hz, page))
                .child(status("installation-field-note",
                    "성분마다 실제 표본 위치가 다릅니다. 값과 함께 좌표를 확인하세요.".to_owned()).text_xs());
        }
        let message = if enabled > 0
        {
            "성분을 선택하면 격자 중앙의 복소 표본과 원본 파일을 확인할 수 있습니다."
        }
        else
        {
            "같은 주파수에 내부 필드를 기록한 두 실행을 선택하세요."
        };
        panel.child(status("installation-field-help", message.to_owned()))
    }
}
