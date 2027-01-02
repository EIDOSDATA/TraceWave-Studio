//! @brief 검사 단계별 대상·상태·실행 규약과 선택한 응답 원문, 다음 조치를 나누어 표시한다.

use super::{Record, export::ExportNotice, navigation::Choice};
use crate::environment::{EnvironmentView, Section, layout::Palette};
use crate::recent_projects::display_path;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, rgb};

/// @brief 아직 실행한 검사가 없을 때는 대상 프로그램을 먼저 밝힌다.
pub(super) const PROGRAM_PROMPT: &str = "CAD와 openEMS 실행 파일의 연결 검사를 실행하세요.";

/// @brief 작업자 응답 실패만 새 작업의 실행 경로 확인으로 안내한다. 설정 저장 거절은 별도로 표시한다.
pub(super) fn failure_impact(response: &Result<String, String>) -> Option<&'static str>
{
    response.is_err().then_some("새 작업을 시작하려면 해당 프로그램의 실행 경로와 응답을 확인하세요. 편집과 저장 결과 조회는 가능합니다.")
}

/// @brief 목록에서 작업자 표로 이동해도 어떤 시점의 저장이 거절됐는지 구별한다.
pub(super) fn save_rejection(record: &Record) -> Option<(String, &str)>
{
    record.outcome.reason().map(|reason| (format!("{} · {}", record.effect(), record.check.checked_at), reason))
}

/// @brief 좁은 진단 창에서는 재시도 문장을 새 줄에 두고 저장한 사유는 그대로 전달한다.
pub(super) fn rejection_lines(reason: &str, narrow: bool) -> String
{
    if narrow
    {
        return reason.replacen(". 잠시 후 ", ".\n잠시 후 ", 1);
    }
    reason.to_owned()
}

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
            ("openems", "openEMS와 CSXCAD", "--help", &record.check.openems),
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
            let button = self.diagnostic_choice(Choice::Worker, index, format!("environment-diagnostic-worker-{id}"), name, cx)
                // Windows의 라디오 단추는 체크 상태로 선택 패턴을 노출한다.
                .role(Role::RadioButton).aria_toggled(if selected { gpui::accesskit::Toggled::True }
                    else { gpui::accesskit::Toggled::False }).w_full().min_w_0().child(title)
                .border_1().border_color(rgb(palette.line))
                .when(selected, |button| button.border_color(rgb(palette.highlight)))
                .focus(move |style| palette.focus.apply(style));
            let key = format!("environment-diagnostic-row-{id}");
            let row = div().id(key.clone()).accessibility_id(key.clone()).role(Role::Row).aria_row_index(index + 1)
                .grid().grid_cols(12).gap_1().p_1().items_center().border_t_1().border_color(rgb(palette.line))
                .when(selected, |row| row.bg(rgb(palette.header)))
                .child(text(&format!("{key}-0"), (index + 1).to_string(), palette.ink)
                    .role(Role::Cell).aria_column_index(0))
                .child(div().id(format!("{key}-1")).role(Role::Cell).aria_column_index(1).col_span(5)
                    .child(button.track_focus(&self.diagnosis_controls.workers[index].focus.clone().tab_stop(selected))))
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
            ("openEMS와 CSXCAD", &record.paths.openems, &record.check.openems,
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
            .child(text("environment-check-scope", record.outcome.scope().caption().to_owned(), palette.ink))
            .when(record.outcome.reason().is_none(), |detail|
            {
                detail.child(text("environment-diagnostic-effect", record.effect().to_owned(), palette.ink))
            })
            .child(text("environment-diagnostic-path", path, palette.ink))
            .child(text("environment-diagnostic-response", message, color));
        if let Some(impact) = failure_impact(response)
        {
            let paths = self.bound_command("environment-diagnostic-paths".into(), "경로와 연결 열기", 23, palette, cx,
                |view, window, cx| view.select(Section::Paths as usize, window, cx));
            detail = detail.child(text("environment-diagnostic-next", next.to_owned(), palette.ink))
                .child(text("environment-diagnostic-impact", impact.to_owned(), palette.ink))
                .child(self.diagnosis_controls.next.track(paths));
        }
        detail
    }

    /// @brief 이 창의 최근 검사와 실제로 내보낼 한 건을 구별하고 물리 검증을 표시하지 않는다.
    pub(in crate::environment) fn diagnostic_panel(&self, palette: Palette, narrow: bool, cx: &mut Context<Self>) -> Div
    {
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(text("environment-diagnostic-history",
                format!("최근 검사 {}건 · 최대 {max}건 · 선택한 기록의 두 응답을 JSON으로 저장", self.diagnosis.records.len(), max = super::RECENT),
                palette.ink));
        let Some(record) = self.diagnosis.current() else
        {
            return panel.child(text("environment-no-check", PROGRAM_PROMPT.to_owned(), palette.ink));
        };
        if let Some(notice) = &self.diagnosis.notice
        {
            let (role, color, summary) = match notice
            {
                ExportNotice::Choosing => (Role::Status, palette.ink, "진단 기록의 저장 위치를 선택하십시오."),
                ExportNotice::Saved(_) => (Role::Status, palette.success, "진단 기록을 저장했습니다. 아래에서 저장 위치를 확인하세요."),
                ExportNotice::Failed(error) => (Role::Alert, palette.caution, error.as_str()),
                ExportNotice::Cancelled => (Role::Status, palette.ink, "진단 기록 저장을 취소했습니다."),
            };
            let label = match notice
            {
                ExportNotice::Saved(path) => format!("진단 기록을 저장했습니다. {} · {} · {}",
                    record.check.checked_at, record.outcome.scope().caption(), path),
                _ => summary.to_owned(),
            };
            panel = panel.child(div().id("environment-diagnostic-notice").accessibility_id("environment-diagnostic-notice")
                .role(role).aria_label(label).text_color(rgb(color)).child(summary.to_owned()));
        }
        let summary = div().id("environment-diagnostic-summary").w_full().min_w_0().flex().flex_col().gap_2()
            .anchor_scroll(Some(self.diagnosis_controls.workers[0].anchor.clone()))
            .when_some(save_rejection(record), |summary, (effect, reason)|
            {
                summary.child(div().min_w_0().flex().flex_col().border_l_2().border_color(rgb(palette.caution)).pl_2()
                    .child(text("environment-diagnostic-effect", effect, palette.caution)
                        .font_weight(FontWeight::SEMIBOLD))
                    .child(text("environment-diagnostic-reason", rejection_lines(reason, narrow), palette.ink)
                            .aria_label(reason.to_owned()).aria_value(reason.to_owned())))
            })
            .child(self.worker_table(record, palette, cx));
        panel.child(self.record_list(palette, narrow, cx))
            .child(summary)
            .when_some(self.diagnosis.notice.as_ref(), |panel, notice|
            {
                if let ExportNotice::Saved(path) = notice
                {
                    return panel.child(text("environment-diagnostic-export-path", format!("진단 기록 저장 위치 · {path}"), palette.ink));
                }
                panel
            })
            .child(self.record_detail(record, palette, cx))
            .child(text("environment-diagnostic-physics",
                "검사 범위 · 경로 및 작업자 응답 · 물리 정확도 미평가 · FDTD 해석 미수행".to_owned(), palette.ink)
                .bg(rgb(palette.header)).p_2())
    }
}
