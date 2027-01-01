//! @brief 실행할 수 없는 분석은 필요한 자료와 지원 단계 및 설명을 조회하는 행으로 구성한다.

use super::{AdvancedView, evidence::Topic};
use serde_json::Value;
use crate::result_view::{status, workbench::command};
use crate::workspace::{Workspace, control};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 승인된 지원 단계, 필요 자료 및 접근성 설명을 함께 둔다.
pub(super) struct Analysis
{
    id: &'static str,
    name: &'static str,
    topic: Topic,
    stage: &'static str,
    evidence: &'static str,
    explanation: &'static str,
}

pub(super) const ANALYSES: [Analysis; 5] = [
    Analysis
    {
        id: "advanced-uwb",
        name: "UWB",
        topic: Topic::Uwb,
        stage: "후속",
        evidence: "광대역 복소 응답·시간 기준",
        explanation: "송수신쌍의 거리·방향·편파, 기준면, 위상 펼침, 시간 원점과 입력 펄스가 필요합니다.",
    },
    Analysis
    {
        id: "advanced-nfc-rfid",
        name: "NFC·RFID",
        topic: Topic::NfcRfid,
        stage: "후속",
        evidence: "근접 결합·부하·칩 임피던스",
        explanation: "NFC는 코일 쌍의 R·L·C, 거리·자세와 부하가 필요합니다. UHF RFID는 주파수·전력·상태별 칩 임피던스, 안테나 임피던스, 칩 접속 기준면과 편파가 필요합니다.",
    },
    Analysis
    {
        id: "advanced-mimo",
        name: "MIMO",
        topic: Topic::Mimo,
        stage: "후속",
        evidence: "다중 포트 행렬·복소 방사 패턴",
        explanation: "필드 기반 포락선 상관계수에는 포트별 복소 방사 패턴, 종단, 손실·편파·좌표와 각도 가중 조건이 필요합니다.",
    },
    Analysis
    {
        id: "advanced-array",
        name: "배열",
        topic: Topic::Array,
        stage: "후속",
        evidence: "소자 위치·여기 위상·상호 결합",
        explanation: "소자 위치·회전, 포트별 여기, 위상 보정, 스캔 각도와 상호 결합 근거가 필요합니다. 물리 배열을 바꾸면 그 배치에 해당하는 해석이 필요합니다.",
    },
    Analysis
    {
        id: "advanced-spatial",
        name: "일반 3차원 안테나",
        topic: Topic::Spatial,
        stage: "장기 로드맵",
        evidence: "공간 도체, 급전과 환경 모델",
        explanation: "공간 도체와 유전체, 급전, 경계 및 환경에 맞는 해석 모델과 독립 검증이 필요합니다. 현재 기본 해석 범위는 지원되는 평면 PCB입니다.",
    },
];

impl Analysis
{
    /// @brief 원본별 확인 내용은 펼친 분석에서만 표시하고 공통 요구 조건은 원본 없이도 제공한다.
    fn description(&self, report: Option<&Value>) -> Div
    {
        let mut panel = div().col_span(12).min_w_0().flex().flex_col().gap_1().px_2().py_1();
        if let Some(evidence) = report.and_then(|report| self.topic.evidence(report))
        {
            let facts = div().flex().flex_wrap().gap_x_3().gap_y_1()
                .child(status("advanced-evidence-source", evidence.source)
                    .flex_none().max_w_full().text_color(rgb(0x1157b3)))
                .child(status("advanced-evidence-views", evidence.views)
                    .flex_none().max_w_full().text_color(rgb(0x1157b3)));
            panel = panel.child(facts)
                .child(status("advanced-evidence-gap", evidence.gap).text_color(rgb(0x20344c)));
        }
        panel.child(status("advanced-explanation", self.explanation.to_owned()))
    }
}

impl AdvancedView
{
    /// @brief 선택 설명은 표의 전체 폭으로 펼치고 단추의 접근성 이름과 펼침 상태를 유지한다.
    pub(super) fn support_table(&self, report: Option<&Value>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let columns = ["분석", "필요한 자료", "지원 단계", "행동"];
        let header = analysis_row("advanced-header".to_owned(), 0)
            .bg(rgb(0xe8edf4))
            .children(columns.into_iter().enumerate().map(|(column, name)|
            {
                analysis_cell(&format!("advanced-header-{column}"), column, Role::ColumnHeader)
                    .aria_label(name).child(name)
            }));
        let generation = self.generation;
        let reveal = self.reveal.clone();
        let anchors = self.row_scroll.clone();
        div().on_children_prepainted(move |_, window, cx|
        {
            if let Some(index) = reveal.take()
            {
                anchors[index].scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        }).id("advanced-support").accessibility_id("advanced-support").role(Role::Table)
            .aria_label("고급 분석 지원 단계").aria_row_count(ANALYSES.len() + 1).aria_column_count(columns.len())
            .text_sm().border_1().border_color(rgb(0xd5deea)).child(header)
            .children(ANALYSES.iter().enumerate().map(|(index, analysis)|
            {
                let id = analysis.id;
                let selected = self.selected == Some(index);
                let title = if selected
                {
                    "접기"
                }
                else
                {
                    "설명 보기"
                };
                let label = if selected
                {
                    format!("{} 설명 접기", analysis.name)
                }
                else
                {
                    format!("{} 설명 보기", analysis.name)
                };
                let button = control(id, title, 42 + index as isize).aria_label(label)
                    .aria_expanded(selected).text_sm().px_1().py_1();
                let action = command(button, cx, move |view, _|
                {
                    if view.tab != crate::result_view::Tab::Advanced || view.advanced.generation != generation
                    {
                        return None;
                    }
                    let panel = &mut view.advanced;
                    panel.selected = toggle(panel.selected, index);
                    panel.reveal.set(panel.selected);
                    Some(panel.scope_focus[index].handle())
                });
                let action = if index == 0 && self.selected.is_none()
                {
                    div().child(action.track_focus(&self.scope_focus[index].handle()))
                }
                else
                {
                    self.scope_focus[index].track(action)
                };
                analysis_row(format!("{id}-row"), index + 1).anchor_scroll(Some(self.row_scroll[index].clone()))
                    .when(index % 2 == 1, |row| row.bg(rgb(0xf4f7fb)))
                    .when(selected, |row| row.bg(rgb(0xeaf3ff)))
                    .child(analysis_cell(&format!("{id}-0"), 0, Role::Cell).aria_label(analysis.name).child(analysis.name))
                    .child(analysis_cell(&format!("{id}-1"), 1, Role::Cell).aria_label(analysis.evidence).child(analysis.evidence))
                    .child(analysis_cell(&format!("{id}-2"), 2, Role::Cell).aria_label(analysis.stage).child(analysis.stage))
                    .child(analysis_cell(&format!("{id}-action"), 3, Role::Cell).child(action))
                    .when(selected, |row|
                    {
                        row.child(analysis.description(report))
                    })
            }))
    }
}

/// @brief 같은 설명은 접고 다른 설명은 한 번에 하나만 펼친다.
pub(super) fn toggle(current: Option<usize>, next: usize) -> Option<usize>
{
    (next < ANALYSES.len() && current != Some(next)).then_some(next)
}

/// @brief 머리글과 본문에서 각 열의 폭을 일정하게 유지한다.
fn analysis_row(id: String, index: usize) -> Stateful<Div>
{
    div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index)
        .grid().grid_cols(12).gap_2().px_2().py_1()
}

/// @brief 설명과 버튼을 같은 접근성 행 안에서 찾을 수 있게 한다.
fn analysis_cell(id: &str, column: usize, role: Role) -> Stateful<Div>
{
    let id: gpui::SharedString = id.to_owned().into();
    div().id(id.clone()).accessibility_id(id).role(role).aria_column_index(column)
        .col_span([3, 5, 2, 2][column]).text_size(gpui::rems(13. / 16.))
}
