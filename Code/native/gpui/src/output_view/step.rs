//! @brief STEP 생성 검토와 게시 당시의 형상 확인 및 별도 재수신을 서로 구분한다.

mod evidence;
mod projection;
mod selection;

use super::{Mode, command, control, label, rows, same_snapshot, section_title};
use crate::orbit::step::Projection;
use crate::result_view::table_with_spans;
use crate::workspace::{FocusTarget, Workspace};
use gpui::{Context, Div, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 현재 보존 기록에서만 표시 메시와 선택한 몸체를 유지한다.
pub(super) struct StepView
{
    binding: Option<projection::Binding>,
    scene: Option<Projection>,
    error: Option<String>,
    open: FocusTarget,
    canvas: FocusTarget,
    scroll: ScrollHandle,
    table: selection::BodyTable,
}

impl StepView
{
    /// @brief 입력 검토와 실제 게시물의 정투영 초점을 분리한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            binding: None,
            scene: None,
            error: None,
            open: FocusTarget::new(190, window, cx),
            canvas: FocusTarget::new(191, window, cx),
            scroll: scroll.clone(),
            table: selection::BodyTable::new(window, cx),
        }
    }

    /// @brief 작업을 닫거나 원본을 바꾸면 이전 개정의 투영을 버린다.
    pub(super) fn clear(&mut self)
    {
        self.table.reset();
        self.binding = None;
        self.scene = None;
        self.error = None;
    }

    /// @brief 검토 중인 원본과 보존 기록의 실제 입력 개정이 다른 경우 안내한다.
    pub(super) fn properties(&self, item: &Value, selected: Option<&Value>) -> Div
    {
        let mut properties = div().w_full().min_w_0().flex().flex_col().gap_2().border_t_1().border_color(rgb(0xd5deea)).pt_2();
        if let Some(body) = self.active_body(item)
        {
            properties = properties.child(selection::properties(body));
        }
        if !item.is_null()
        {
            let source = &item["snapshot"];
            let revision = source["revision_id"].as_str().unwrap_or("미기록");
            properties = properties.child(section_title("보존 기록의 원본").text_sm())
                .child(label("output-step-record-input", format!("기록의 입력 개정 {revision}")))
                .when_some(source["snapshot_id"].as_str(), |panel, id|
                    panel.child(label("output-step-record-snapshot", format!("스냅샷 {id}"))))
                .when(selected.is_some_and(|selection| !same_snapshot(selection, source)), |panel|
                {
                    panel.child(label("output-step-source-different",
                        "열어 둔 기록과 현재 선택한 출력 원본이 다릅니다.".to_owned()).bg(rgb(0xfff6e8)).p_2())
                });
        }
        properties.child(section_title("검수 범위").text_sm())
            .child(label("output-step-independent", evidence::independent(item).to_owned()).bg(rgb(0xfff6e8)).p_2())
            .child(label("output-step-boundary", "화면에 보이는 층과 실제 출력 포함 목록을 따로 확인하세요.".to_owned()))
    }

    /// @brief STEP 전용 투영이 반환한 포함 수만 표시하고 도면이나 일반 CAD 메시를 대신 그리지 않는다.
    pub(super) fn preview(&self, preview: &Value) -> Div
    {
        let fields = [("shape_count", "명시 형상"), ("layer_count", "층"),
            ("surface_count", "표면"), ("environment_count", "환경 부품")];
        let entries = fields.into_iter().map(|(key, name)|
        {
            let count = preview[key].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}개"));
            (format!("output-step-included-{key}"), vec![name.to_owned(), count])
        }).collect();
        let id = preview["snapshot"]["snapshot_id"].as_str().unwrap_or("미기록");
        let message = if preview["runtime_configured"] == true
        {
            "STEP 출력 목록은 PCB 해석에 포함되는 대상과 다를 수 있습니다. 가져온 STEP 형상의 전자기 해석은 지원하지 않습니다. 표시 메시가 있는 게시 기록에서 정투영을 열 수 있습니다."
        }
        else
        {
            "STEP을 만들려면 환경 설정에서 OCCT 실행 파일의 경로를 확인하세요. 보존 기록은 지금 열 수 있습니다."
        };
        div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(label("output-step-preview-snapshot", format!("검토한 봉인 원본 {id}")))
            .child(table_with_spans("output-step-inclusion", "STEP 생성 전 포함 범위", &["대상", "포함 개수"], &[3, 2], entries))
            .child(label("output-step-preview-policy", message.to_owned()))
    }

    /// @brief 실패·취소 기록에는 성공 근거를 붙이지 않고 원본의 읽기 전용 검토로 돌아간다.
    pub(super) fn record(&self, item: &Value, details: bool, cx: &mut Context<Workspace>) -> Div
    {
        if item["state"] != "completed"
        {
            return unfinished(item, cx);
        }
        if item["operation_method"] == "geometry.build"
        {
            return div().child(label("output-step-geometry-only", "일반 CAD 형상 작업은 STEP 게시 기록과 구분합니다.".to_owned()));
        }
        let (summary, table) = evidence::render(self, item, details, cx);
        summary.child(self.projection(item, table, cx))
    }
}

/// @brief 남아 있는 봉인 원본만 다시 검토하며 취소된 요청을 재접수하지 않는다.
fn unfinished(item: &Value, cx: &mut Context<Workspace>) -> Div
{
    let state = super::state(&item["state"]);
    let mut panel = div().flex().flex_col().gap_2().child(label("output-step-incomplete",
        format!("{state} · 이 기록에 완료된 형상 검수 결과가 없습니다.")));
    if !matches!(item["state"].as_str(), Some("failed" | "cancelled" | "interrupted"))
    {
        return panel;
    }
    let source = item["snapshot"].clone();
    if !same_snapshot(&source, &source)
    {
        return panel.child(label("output-step-recovery-required", "원래 개정의 봉인 원본을 선택한 뒤 다시 검토하세요.".to_owned()));
    }
    let button = control("output-step-recover", "원래 입력으로 다시 검토", 190);
    panel = panel.child(command(button, cx, move |view, project, cx|
    {
        if view.mode != Mode::Step || !same_snapshot(&source, &view.detail["snapshot"])
        {
            return Ok(None);
        }
        if view.snapshot.as_ref().is_some_and(|selected| !same_snapshot(selected, &source))
        {
            return Err(tracewave_core::Error::Conflict("선택한 원본을 유지했습니다. 기록과 같은 봉인 원본을 선택하세요."));
        }
        view.pick_snapshot(project, source.clone(), 0)?;
        view.review(project, cx)?;
        Ok(Some(view.review_focus.handle()))
    }));
    panel
}
