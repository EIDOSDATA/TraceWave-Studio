//! @brief 검사 단계별 대상·상태·실행 규약과 선택한 응답 원문, 다음 조치를 나누어 표시한다.

use super::{Record, navigation::movement};
use crate::environment::{EnvironmentView, Section, controls::{activate, command}, layout::Palette};
use crate::recent_projects::display_path;
use crate::workspace::control_frame_base;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Stateful, div, prelude::*, rgb};

/// @brief 시각적인 경로 줄바꿈과 원문 접근성 값을 구별한다.
fn text(id: &str, value: String, color: u32) -> Stateful<Div>
{
    let shown = value.replace('\\', "\\\u{200b}").replace('/', "/\u{200b}");
    div().id(id.to_owned()).accessibility_id(id.to_owned()).role(Role::Label)
        .min_w_0().text_color(rgb(color)).aria_value(value).child(shown)
}

impl EnvironmentView
{
    /// @brief 실제 실행한 두 작업자의 명령과 상태를 시안의 단계 표에 표시한다.
    fn worker_table(&self, record: &Record, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let labels = ["단계", "대상", "상태", "검사 내용"];
        let header = div().id("environment-diagnostic-header").role(Role::Row).aria_row_index(0)
            .grid().grid_cols(12).gap_1().p_1().bg(rgb(palette.header))
            .children(labels.into_iter().enumerate().map(|(index, name)|
            {
                div().id(format!("environment-diagnostic-column-{index}")).role(Role::ColumnHeader)
                    .aria_column_index(index).aria_label(name).col_span([1, 5, 3, 3][index]).child(name)
            }));
        let mut table = div().id("environment-diagnostic-table").accessibility_id("environment-diagnostic-table")
            .role(Role::Table).aria_label("검사 단계, 대상, 상태, 검사 내용").aria_row_count(3).aria_column_count(4)
            .w_full().min_w_0().text_sm().border_1().border_color(rgb(palette.line)).child(header);
        for (index, (id, title, probe, response)) in [
            ("cad", "OCCT CAD 작업자", "--probe", &record.check.cad),
            ("openems", "openEMS / CSXCAD", "--help", &record.check.openems),
        ].into_iter().enumerate()
        {
            let selected = index == self.diagnosis.worker;
            let (state, color) = if response.is_ok()
            {
                ("응답 확인", palette.success)
            }
            else
            {
                ("확인 필요", palette.caution)
            };
            let name = format!("{title} · {state}");
            let button = control_frame_base(format!("environment-diagnostic-worker-{id}"), name, 20 + index as isize)
                .role(Role::RadioButton).aria_selected(selected).w_full().min_w_0().child(title)
                .border_1().border_color(rgb(palette.line))
                .when(selected, |button| button.border_color(rgb(palette.highlight)))
                .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline())
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    if let Some(next) = movement(index, 2, event.keystroke.key.as_str())
                    {
                        cx.stop_propagation();
                        view.select_diagnostic_worker(next, window, cx);
                    }
                }));
            let button = activate(button, cx, move |view, window, cx| view.select_diagnostic_worker(index, window, cx));
            let key = format!("environment-diagnostic-row-{id}");
            let row = div().id(key.clone()).accessibility_id(key.clone()).role(Role::Row).aria_row_index(index + 1)
                .grid().grid_cols(12).gap_1().p_1().items_center().border_t_1().border_color(rgb(palette.line))
                .when(selected, |row| row.bg(rgb(palette.header)))
                .child(text(&format!("{key}-0"), (index + 1).to_string(), palette.ink)
                    .role(Role::Cell).aria_column_index(0))
                .child(div().id(format!("{key}-1")).role(Role::Cell).aria_column_index(1).col_span(5)
                    .child(self.diagnosis_controls.workers[index].track(button)))
                .child(text(&format!("{key}-2"), state.to_owned(), color).role(Role::Cell).aria_label(state).aria_column_index(2).col_span(3))
                .child(text(&format!("{key}-3"), probe.to_owned(), palette.ink).role(Role::Cell).aria_label(probe).aria_column_index(3).col_span(3));
            table = table.child(row);
        }
        table
    }

    /// @brief 원래 시각과 상태, 경로, 원인과 검사 범위를 보존하고 경로 수정은 명시 명령으로만 시작한다.
    fn record_detail(&self, record: &Record, palette: Palette, cx: &mut Context<Self>) -> Div
    {
        let (title, path, response, next) = if self.diagnosis.worker == 0
        {
            ("OCCT CAD 작업자", &record.paths.cad, &record.check.cad,
                "경로와 연결에서 CAD 실행 파일과 OCCT 라이브러리를 확인하십시오.")
        }
        else
        {
            ("openEMS / CSXCAD", &record.paths.openems, &record.check.openems,
                "경로와 연결에서 openEMS 실행 파일과 같은 배포본의 CSXCAD를 확인하십시오.")
        };
        let (message, color) = match response
        {
            Ok(detail) => (format!("응답과 버전 · {detail}"), palette.success),
            Err(error) => (format!("원인 · {error}"), palette.caution),
        };
        let path = path.as_deref().map_or_else(|| "경로 미구성".to_owned(), display_path);
        let mut detail = div().w_full().min_w_0().flex().flex_col().gap_1().border_1().border_color(rgb(palette.line)).p_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{title} 검사 상세")))
            .child(text("environment-checked-at", format!("검사 시각 · {}", record.check.checked_at), palette.ink))
            .child(text("environment-check-scope", record.scope.caption().to_owned(), palette.ink))
            .child(text("environment-diagnostic-effect", record.effect().to_owned(), palette.ink))
            .child(text("environment-diagnostic-path", path, palette.ink))
            .child(text("environment-diagnostic-response", message, color));
        if response.is_err()
        {
            let paths = command("environment-diagnostic-paths".into(), "경로와 연결 열기", 23, palette, cx,
                |view, window, cx| view.select(Section::Paths as usize, window, cx));
            detail = detail.child(text("environment-diagnostic-next", next.to_owned(), palette.ink))
                .child(text("environment-diagnostic-impact",
                    "해당 작업자의 새 작업은 연결을 확인한 뒤 진행하십시오. 편집과 저장 결과 조회는 가능합니다.".to_owned(),
                    palette.ink))
                .child(self.diagnosis_controls.next.track(paths));
        }
        detail
    }

    /// @brief 이 창의 최근 검사와 실제로 내보낼 한 건을 구별하고 물리 검증을 표시하지 않는다.
    pub(in crate::environment) fn diagnostic_panel(&self, palette: Palette, narrow: bool, cx: &mut Context<Self>) -> Div
    {
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(text("environment-diagnostic-history",
                format!("이 창의 최근 검사 {}건 · 최대 8건 · 선택한 시각의 두 응답을 함께 저장", self.diagnosis.records.len()),
                palette.ink));
        let Some(record) = self.diagnosis.current() else
        {
            return panel.child(text("environment-no-check", "연결 검사를 실행하십시오.".to_owned(), palette.ink));
        };
        if let Some((notice, failed)) = &self.diagnosis.notice
        {
            let (role, color) = if *failed
            {
                (Role::Alert, palette.caution)
            }
            else
            {
                (Role::Status, palette.ink)
            };
            panel = panel.child(div().id("environment-diagnostic-notice").accessibility_id("environment-diagnostic-notice")
                .role(role).aria_label(notice.clone()).text_color(rgb(color)).child(notice.clone()));
        }
        panel.child(self.record_list(palette, narrow, cx))
            .child(self.worker_table(record, palette, cx))
            .child(self.record_detail(record, palette, cx))
            .child(text("environment-diagnostic-physics",
                "검사 범위 · 경로 및 작업자 응답 · 물리 정확도 미평가 · FDTD 해석 미수행".to_owned(), palette.ink)
                .bg(rgb(palette.header)).p_2())
    }
}
