//! @brief 저장된 STEP의 실제 재검사를 별도 실행하고 늦게 도착한 응답을 구별한다.

use super::{PartEditor, Workspace, control, label, section_title};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::native_cad_worker;
use uuid::Uuid;

/// @brief 재검사는 프로젝트를 편집하거나 새 원본의 적용 권한을 발급하지 않는다.
pub(super) enum Inspection
{
    Idle,
    Running(Uuid),
    Ready(Value),
    Failed(String),
}

/// @brief 전체 해시를 접근성 값으로 유지하면서 좁은 창의 시각 표시만 나눈다.
pub(super) fn digest(id: &'static str, title: &str, value: &Value) -> Stateful<Div>
{
    let hash = value.as_str().unwrap_or("미정");
    let mut lines = String::new();
    for (index, ch) in hash.chars().enumerate()
    {
        if index.is_multiple_of(24)
        {
            lines.push('\n');
        }
        lines.push(ch);
    }
    label(id, format!("{title}{lines}")).aria_value(format!("{title} {hash}"))
}

impl PartEditor
{
    /// @brief 배치 전 원본의 검사 결과와 편집한 배치 수량을 분리한다.
    pub(super) fn inspection_panel(&self, cx: &mut Context<Workspace>) -> Div
    {
        let step = &self.source.report["step"];
        let mut panel = div().min_w_0().flex().flex_col().gap_2().child(section_title("봉인 STEP 원본"));
        let Some(name) = step["name"].as_str() else
        {
            return panel.child(label("part-step-none", "이 물체에는 외부 STEP 원본이 없습니다.".to_owned()));
        };
        panel = panel.child(label("part-step-name", name.to_owned()))
            .child(digest("part-step-sha256", "원본 SHA-256", &step["sha256"]));
        if self.review.is_none() && !matches!(self.inspection, Inspection::Running(_))
        {
            let draft = self.draft.id();
            panel = panel.child(control("part-step-inspect", "봉인 STEP 재검사", 18)
                .track_focus(&self.inspection_target.focus)
                .on_click(cx.listener(move |workspace, _, _, cx| workspace.inspect_part(draft, cx))));
        }
        match &self.inspection
        {
            Inspection::Idle =>
            {
                let status = if self.source.report["cad_configured"] == true
                {
                    "배치 전 원본의 단위와 고체 수를 OCCT로 검사할 수 있습니다."
                }
                else
                {
                    "OCCT 작업자 미연결 · 환경 설정에서 실행 경로를 확인하십시오."
                };
                panel.child(label("part-step-idle", status.to_owned()))
            }
            Inspection::Running(_) => panel.child(label("part-step-progress", "OCCT로 봉인 원본을 검사하고 있습니다.".to_owned())
                .role(Role::Status)),
            Inspection::Failed(error) => panel.child(label("part-step-error", error.clone())
                .role(Role::Alert).aria_label(error.clone()).text_color(rgb(0x942b1b))),
            Inspection::Ready(report) =>
            {
                let unit = report["source_length_unit"].as_str().unwrap_or("미정");
                let status = format!("OCCT 재검사 완료 · {unit} × {} → mm · 고체 {}개",
                    report["source_to_mm"], report["solid_count"]);
                let volume = report["volume_mm3"].as_f64().map_or_else(|| "미정".to_owned(), |mm3| format!("{mm3:.6}"));
                panel.child(label("part-step-result", status.clone()).role(Role::Status).aria_label(status))
                    .child(label("part-step-volume", format!("원본 부피 {volume} mm³")))
                    .child(label("part-step-match", "저장한 SHA-256 일치 · 배치 전 형상 확인".to_owned()))
                    .child(digest("part-step-worker", "작업자 SHA-256", &report["worker_sha256"]))
            }
        }
    }
}

impl Workspace
{
    /// @brief 검증한 원본 사본만 백그라운드에 넘기고 작업 영역이나 쓰기 잠금을 공유하지 않는다.
    fn inspect_part(&mut self, draft: gpui::EntityId, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        let Some(id) = editor.source.id else
        {
            return;
        };
        if editor.draft.id() != draft || editor.review.is_some()
            || editor.departure.is_some() || editor.import.is_some()
            || matches!(editor.inspection, Inspection::Running(_))
        {
            return;
        }
        let Some(worker) = native_cad_worker().filter(|path| path.is_file()) else
        {
            editor.inspection = Inspection::Failed("환경 설정에서 OCCT 작업자 실행 파일을 지정하십시오.".to_owned());
            cx.notify();
            return;
        };
        let revision = editor.source.revision;
        let project = self.project.id();
        let inspect = match self.project.prepare_desktop_part_step(revision, id, &worker)
        {
            Ok(inspect) => inspect,
            Err(error) =>
            {
                editor.inspection = Inspection::Failed(error.to_string());
                cx.notify();
                return;
            }
        };
        let request = Uuid::new_v4();
        editor.inspection = Inspection::Running(request);
        cx.spawn(async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move
            {
                inspect()
            }).await;
            let _ = entity.update(cx, |workspace, cx|
            {
                let Some(editor) = &mut workspace.part_editor else
                {
                    return;
                };
                if !matches!(editor.inspection, Inspection::Running(token) if token == request)
                    || editor.source.id != Some(id) || editor.source.revision != revision
                {
                    return;
                }
                editor.inspection = if workspace.project.id() != project || workspace.project.head() != revision
                {
                    Inspection::Failed("원본 개정이 바뀌었습니다. 외부 물체를 다시 여십시오.".to_owned())
                }
                else
                {
                    match result
                    {
                        Ok(report) if report["record_id"] == json!(id) && report["revision_id"] == json!(revision)
                            && report["sha256"] == editor.source.report["step"]["sha256"] => Inspection::Ready(report),
                        Ok(_) => Inspection::Failed("검사 결과의 개정, 물체 ID 또는 SHA-256이 다릅니다.".to_owned()),
                        Err(error) => Inspection::Failed(error.to_string()),
                    }
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
