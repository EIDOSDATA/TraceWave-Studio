//! @brief 고정 결과의 근거와 고급 분석별 지원 단계 및 필요 자료를 표시한다.

use gpui::{
    Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window,
    div, prelude::*, px, rgb,
};
use serde_json::Value;

use super::{action, array, network::impedance, status, table_with_spans};
use crate::workspace::{Workspace, control, scroll_focus_if, section_title};

struct Analysis
{
    id: &'static str,
    name: &'static str,
    button: &'static str,
    stage: &'static str,
    evidence: &'static str,
    explanation: &'static str,
}

const ANALYSES: [Analysis; 5] = [
    Analysis {
        id: "advanced-uwb",
        name: "UWB",
        button: "UWB 설명 보기",
        stage: "후속",
        evidence: "광대역 복소 전달 응답과 시간 기준",
        explanation: "송수신쌍, 거리, 방향·편파, 기준면, 위상 펼침, 시간 원점과 입력 펄스가 필요합니다. 단일 포트 반사에는 송수신 전달 지연 근거가 없습니다.",
    },
    Analysis {
        id: "advanced-nfc-rfid",
        name: "NFC / RFID",
        button: "NFC / RFID 설명 보기",
        stage: "후속",
        evidence: "근접 결합과 부하 / 태그 칩 임피던스",
        explanation: "NFC는 코일 쌍의 R·L·C, 거리·자세와 부하가 필요합니다. UHF RFID는 주파수·전력·상태별 칩 임피던스, 안테나 임피던스, 칩 접속 기준면과 편파가 필요합니다.",
    },
    Analysis {
        id: "advanced-mimo",
        name: "MIMO",
        button: "MIMO 설명 보기",
        stage: "후속",
        evidence: "다중 포트 행렬과 복소 방사 패턴 상관",
        explanation: "전체 S 행렬, 포트 종단, 포트별 복소 방사 패턴, 손실·편파·좌표와 각도 가중 조건이 필요합니다. 필드 기반 포락선 상관계수는 포트별 복소 패턴을 사용합니다.",
    },
    Analysis {
        id: "advanced-array",
        name: "배열",
        button: "배열 설명 보기",
        stage: "후속",
        evidence: "소자별 위치·여기 위상과 상호 결합",
        explanation: "소자 위치·회전, 포트별 여기, 위상 보정, 스캔 각도와 상호 결합 근거가 필요합니다. 물리 배열을 바꾸면 그 배치에 해당하는 해석이 필요합니다.",
    },
    Analysis {
        id: "advanced-spatial",
        name: "일반 3차원 안테나",
        button: "일반 3차원 안테나 설명 보기",
        stage: "장기 로드맵",
        evidence: "공간 도체, 급전과 환경 모델",
        explanation: "공간 도체와 유전체, 급전, 경계 및 환경에 맞는 해석 모델과 독립 검증이 필요합니다. 현재 기본 해석 범위는 지원되는 평면 PCB입니다.",
    },
];

pub(super) struct AdvancedView
{
    selected: Option<usize>,
    scope_focus: [FocusHandle; ANALYSES.len()],
    row_scroll: [ScrollAnchor; ANALYSES.len()],
    _scroll: [Subscription; ANALYSES.len()],
}

impl AdvancedView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scope_focus = std::array::from_fn(|index| cx.focus_handle().tab_index(42 + index as isize).tab_stop(true));
        let row_scroll = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let subscriptions = std::array::from_fn(|index| {
            scroll_focus_if(&scope_focus[index], &row_scroll[index], Window::last_input_was_keyboard, window, cx)
        });
        Self { selected: None, scope_focus, row_scroll, _scroll: subscriptions }
    }

    /// @brief 선택 원본의 조건과 분석 지원 범위를 함께 표시한다.
    pub(super) fn render(&self, detail: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let table = div().flex_1().min_w(px(350.)).flex().flex_col().gap_3()
            .child(status("advanced-r1", "현재 R1 평면 PCB 해석은 아래 고급 분석 입력 없이 실행할 수 있습니다.".to_owned()))
            .child(self.support_table(cx))
            .when(detail.is_object(), |panel| panel.child(port_conditions(&detail["descriptor"])));
        div().flex().flex_wrap().items_start().gap_3()
            .child(table)
            .child(source_conditions(detail))
    }

    fn support_table(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let columns = ["분석", "필요한 자료", "지원 단계", "행동"];
        let header = analysis_row("advanced-header".to_owned(), 0)
            .bg(rgb(0xe8edf4))
            .children(columns.into_iter().enumerate().map(|(column, name)| {
                analysis_cell(&format!("advanced-header-{column}"), column, Role::ColumnHeader)
                    .aria_label(name).child(name)
            }));
        div().id("advanced-support").accessibility_id("advanced-support").role(Role::Table)
            .aria_label("고급 분석 지원 단계").aria_row_count(ANALYSES.len() + 1).aria_column_count(columns.len())
            .text_sm().border_1().border_color(rgb(0xd0d8e3)).child(header)
            .children(ANALYSES.iter().enumerate().map(|(index, analysis)| {
                let id = analysis.id;
                let selected = self.selected == Some(index);
                analysis_row(format!("{id}-row"), index + 1).anchor_scroll(Some(self.row_scroll[index].clone()))
                    .bg(rgb(if selected { 0xe5eefc } else if index % 2 == 0 { 0xffffff } else { 0xf4f6f9 }))
                    .child(analysis_cell(&format!("{id}-0"), 0, Role::Cell)
                        .aria_label(analysis.name).child(analysis.name))
                    .child(analysis_cell(&format!("{id}-1"), 1, Role::Cell).flex().flex_col().gap_1()
                        .aria_label(analysis.evidence).child(analysis.evidence)
                        .when(selected, |cell| {
                            cell.child(status("advanced-explanation", analysis.explanation.to_owned()))
                        }))
                    .child(analysis_cell(&format!("{id}-2"), 2, Role::Cell)
                        .aria_label(analysis.stage).child(analysis.stage))
                    .child(analysis_cell(&format!("{id}-action"), 3, Role::Cell).child(
                        control(id, "설명 보기", 42 + index as isize).aria_label(analysis.button)
                            .aria_expanded(selected).track_focus(&self.scope_focus[index])
                            .on_click(action(cx, move |view, _| {
                                view.advanced.selected = (view.advanced.selected != Some(index)).then_some(index);
                            })),
                    ))
            }))
    }
}

fn analysis_row(id: String, index: usize) -> Stateful<Div>
{
    div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index)
        .grid().grid_cols(11).gap_2().px_2().py_1()
}

fn analysis_cell(id: &str, column: usize, role: Role) -> Stateful<Div>
{
    let id: gpui::SharedString = id.to_owned().into();
    div().id(id.clone()).accessibility_id(id).role(role).aria_column_index(column)
        .col_span([2, 4, 2, 3][column])
}

fn source_conditions(detail: &Value) -> Stateful<Div>
{
    let panel = div().id("advanced-result-conditions").accessibility_id("advanced-result-conditions")
        .role(Role::Group).aria_label("선택한 결과 조건")
        .w(px(234.)).max_w_full().flex_none().flex().flex_col().gap_2().p_2()
        .bg(rgb(0xf8fafc)).border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
        .child(section_title("결과 조건"));
    if detail.is_null()
    {
        return panel.child(status("advanced-select-source", "결과 원본을 선택하면 당시 조건을 확인할 수 있습니다.".to_owned()));
    }
    let descriptor = &detail["descriptor"];
    let states = &detail["states"];
    let revision = shown(&detail["source_revision"]["id"]);
    let library = detail["source_document_role"] == "library_anchor";
    let revision_label = if library { "조회 개정" } else { "입력 개정" };
    let design = if detail["is_current_design"] == true { "현재 설계" } else { "과거 설계" };
    let condition = format!("{revision_label} {revision} · {design}");
    let source_snapshot = &descriptor["source_snapshot"];
    let ports = array(&descriptor["port_ids"]);
    let samples = descriptor["sample_count"].as_u64().unwrap_or_default();
    let missing = descriptor["invalid_value_count"].as_u64().unwrap_or_default();
    let kind = shown(&descriptor["parameter_kind"]);
    let radiation = recorded(&detail["available_views"]["radiation"]);
    let fields = recorded(&detail["available_views"]["field"]);
    let numerical = validation_state(&states["numerical"]);
    let physical = validation_state(&states["physics"]);
    let fabrication = validation_state(&states["manufacturing"]);
    let measurement = validation_state(&states["measurement"]);
    panel.child(status("advanced-source", shown(&detail["label"]).to_owned()))
        .child(status("advanced-revision", condition))
        .when(detail["source"]["kind"] == "solver", |panel| {
            panel.when_some(detail["source"]["artifact_id"].as_str(), |panel, id| {
                panel.child(status("advanced-run", format!("실행 {id}")))
            })
        })
        .when_some(detail["source"]["snapshot_id"].as_str(), |panel, id| {
            panel.child(status("advanced-snapshot", format!("보존 스냅샷 {id}")))
        })
        .when(library, |panel| {
            panel.when_some(source_snapshot["revision_id"].as_str(), |panel, id| {
                panel.child(status("advanced-input-revision", format!("원래 입력 개정 {id}")))
            })
        })
        .when_some(source_snapshot["snapshot_id"].as_str(), |panel, id| {
            panel.child(status("advanced-input-snapshot", format!("원래 입력 스냅샷 {id}")))
        })
        .child(status("advanced-data", format!("{kind} 복소 자료 · {}포트 · 주파수 {samples}개 · 미유효 행렬값 {missing}개", ports.len())))
        .child(status("advanced-recordings", format!("방사 조회 {radiation} · 내부 필드 조회 {fields}")))
        .child(status("advanced-validation", format!("수치 검증 {numerical} · 물리 검증 {physical} · 제작 {fabrication} · 측정 {measurement}")))
        .child(status("advanced-digest", format!("자료 SHA-256 {}", shown(&detail["pin"]["dataset_sha256"]))))
}

fn port_conditions(descriptor: &Value) -> Stateful<Div>
{
    let names = array(&descriptor["port_names"]);
    let z0 = array(&descriptor["z0_ohm"]);
    let planes = array(&descriptor["reference_planes"]);
    let impedance_column = if descriptor["z0_frequency_dependent"] == true { "첫 주파수 Z0" } else { "Z0" };
    let rows = array(&descriptor["port_ids"]).iter().enumerate().map(|(index, id)| {
        let name = names.get(index).and_then(Value::as_str).unwrap_or_else(|| shown(id));
        let reference = z0.get(index).map_or_else(|| "미기록".to_owned(), impedance);
        let plane = planes.get(index).map_or("미기록", shown);
        (format!("advanced-basis-{index}"), vec![format!("{}번 {name}", index + 1), reference, plane.to_owned()])
    }).collect();
    table_with_spans("advanced-basis", "고정 복소 자료 포트와 기준", &["포트", impedance_column, "기준면"], &[3, 2, 5], rows)
}

fn shown(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.is_empty()).unwrap_or("미기록")
}

fn recorded(value: &Value) -> &'static str
{
    match value.as_bool()
    {
        Some(true) => "가능",
        Some(false) => "미제공",
        None => "미정",
    }
}

pub(super) fn validation_state(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("not_established") => "미확립",
        Some("not_assessed") => "미평가",
        Some("not_recorded") => "미기록",
        Some("unknown") | None => "미정",
        Some(state) => state,
    }
}
