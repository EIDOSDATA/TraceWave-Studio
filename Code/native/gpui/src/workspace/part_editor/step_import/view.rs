//! @brief STEP의 원본 근거와 새 설치 위치, 저장 전 개정을 나란히 확인한다.

use super::super::inspection::digest;
use super::super::model::field;
use super::super::panels::panel;
use super::super::{Departure, control, label, named_control, section_title};
use super::{Import, PartEditor, Registration, Uuid, Workspace, rows};
use gpui::{App, Context, Div, Role, Window, div, prelude::*, px, rgb};

impl Registration
{
    /// @brief 등록을 취소할 때 기존 물체 대신 새 원본과 사용자가 입력한 이름, 사유, 배치 대상을 확인한다.
    pub(in crate::workspace::part_editor) fn cancel_summary(&self, cx: &App) -> Div
    {
        let file = self.proof.report()["name"].as_str().unwrap_or("이름 미정");
        let scenario = self.scenario.map_or_else(|| "미선택".to_owned(), |id| id.to_string());
        let mut details = div().flex().flex_col().gap_2()
            .child(label("part-leave-file", format!("STEP 원본  {file}")))
            .child(label("part-leave-scenario", format!("설치 시나리오  {scenario}")));
        if let (Ok(name), Ok(reason)) = (self.name.value(cx), self.reason.value(cx))
        {
            details = details.child(label("part-leave-object", format!("새 물체 이름  {name}")))
                .child(label("part-leave-reason", format!("등록 사유  {reason}")));
        }
        details
    }
}

impl PartEditor
{
    /// @brief 이 화면의 취소는 새 물체를 등록하기 전에만 제공한다.
    pub(in crate::workspace::part_editor) fn import_view(&self, import: &Import,
        window: &mut Window, cx: &mut Context<Workspace>) -> Div
    {
        let ready = matches!(import, Import::Ready(_));
        let body = match import
        {
            Import::Choosing(_) => panel().child(label("part-import-choosing", "STEP 파일을 선택하십시오.".to_owned())),
            Import::Inspecting(_) => panel().child(label("part-import-progress",
                "OCCT로 STEP 원본을 검사하고 있습니다.".to_owned()).role(Role::Status)),
            Import::Failed => panel().child(section_title("새 물체를 등록하지 않았습니다"))
                .child(label("part-import-limit", "원본은 자체 포함 .step 또는 .stp 파일이어야 하며 프로젝트 전체 한도는 48 KiB입니다.".to_owned())),
            Import::Ready(draft) => self.review_panels(draft, window, cx),
            Import::Registered => self.registered_panel(),
        };
        let actions = if self.applied.is_some()
        {
            self.actions(cx)
        }
        else
        {
            div().flex().flex_wrap().gap_2()
                .when(ready, |bar| bar.child(control("part-import-apply", "새 물체 등록", 30)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.register_step_import(window, cx)))))
                .child(control("part-import-cancel", "가져오기 취소", 31).track_focus(&self.action_focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_part(Departure::CancelImport, window, cx))))
        };
        div().flex().flex_col().gap_2().flex_1().min_h_0().w_full()
            .child(crate::heading("part-import-title", "새 STEP 물체 가져오기".into()))
            .child(label("part-import-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(div().id("part-import-scroll").flex_1().min_h_0().w_full().pr_2().overflow_y_scroll()
                .track_scroll(&self.scroll).child(body))
            .when_some(self.applied, |view, revision|
            {
                let status = format!("적용한 개정 {revision} · 미저장 · Ctrl+S 저장");
                view.child(label("part-status", status.clone()).role(Role::Status).aria_label(status))
            })
            .when_some(self.error.as_ref(), |view, error| view.child(label("part-import-error", error.clone())
                .role(Role::Alert).aria_label(error.clone()).text_color(rgb(0x942b1b))))
            .child(actions)
    }

    /// @brief 같은 이름의 시나리오도 식별자로 구분하고 활성 상태와 등록 대상을 따로 표시한다.
    fn review_panels(&self, draft: &Registration, window: &Window, cx: &mut Context<Workspace>) -> Div
    {
        let report = draft.proof.report();
        let name = report["name"].as_str().unwrap_or("미정");
        let unit = report["source_length_unit"].as_str().unwrap_or("미정");
        let volume = report["volume_mm3"].as_f64().map_or_else(|| "미정".to_owned(), |v| format!("{v:.6}"));
        let result = format!("OCCT 검사 완료 · {unit} × {} → mm · 고체 {}개", report["source_to_mm"], report["solid_count"]);
        let source = panel().flex_1().child(section_title("선택한 원본"))
            .child(label("part-import-file", format!("{name} · {} 바이트", report["bytes"])))
            .child(label("part-import-result", result.clone()).role(Role::Status).aria_label(result))
            .child(label("part-import-volume", format!("원본 부피 {volume} mm³")))
            .child(digest("part-import-sha256", "원본 SHA-256", &report["sha256"]))
            .child(digest("part-import-worker", "작업자 SHA-256", &report["worker_sha256"]));
        let mut scenarios = div().flex().flex_wrap().gap_1();
        for (index, row) in rows(&self.source.report["records"]["scenario"]).iter().enumerate()
        {
            let Some(id) = row["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else
            {
                continue;
            };
            let selected = draft.scenario == Some(id);
            let active = row["id"] == self.source.report["active_scenario_id"];
            let mut title = row["name"].as_str().unwrap_or("이름 미정").to_owned();
            if active
            {
                title.push_str(" · 활성");
            }
            if selected
            {
                title.push_str(" · 선택됨");
            }
            scenarios = scenarios.child(named_control(format!("part-import-scenario-{id}"),
                format!("{title} · {:.8}", id.to_string()), index as isize + 1)
                .aria_label(format!("{title} · {id}"))
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    if let Some(editor) = &mut workspace.part_editor
                        && let Some(Import::Ready(draft)) = &mut editor.import
                    {
                        draft.scenario = Some(id);
                        editor.error = None;
                        cx.notify();
                    }
                })));
        }
        let settings = panel().flex_1().child(section_title("설치 시나리오")).child(scenarios)
            .child(draft.name.row()).child(draft.reason.row())
            .child(section_title("새 물체의 초기 배치"))
            .child(label("part-import-pose", "X · Y · Z  0 mm    |    Z축 회전  0°".to_owned()))
            .child(label("part-import-flags", "3D 표시 켜짐 · STEP 출력과 해석에서 제외".to_owned()))
            .child(label("part-import-hint", "기존 물체와 활성 시나리오는 유지됩니다. 등록 후 개정을 저장하면 배치를 편집할 수 있습니다.".to_owned()));
        let narrow = window.viewport_size().width < px(920.);
        div().w_full().flex().gap_3().items_start()
            .when(narrow, |layout| layout.flex_col())
            .child(settings.when(narrow, |item| item.flex_none().w_full()))
            .child(source.when(narrow, |item| item.flex_none().w_full()))
    }

    /// @brief 등록한 개정에서 다시 읽은 새 물체의 식별자와 원본을 표시한다.
    fn registered_panel(&self) -> Div
    {
        let Some(report) = self.published.as_ref() else
        {
            return panel().child(section_title("등록한 개정에서 새 물체를 다시 읽지 못했습니다"));
        };
        let name = field(report, "name")["value"].as_str().unwrap_or("미정");
        let id = report["record_id"].as_str().unwrap_or("미정");
        let file = report["step"]["name"].as_str().unwrap_or("미정");
        panel().child(section_title("새 외부 물체 등록 완료"))
            .child(label("part-import-registered", format!("{name} · {id}")))
            .child(label("part-import-file", file.to_owned()))
            .child(digest("part-import-sha256", "봉인 원본 SHA-256", &report["step"]["sha256"]))
    }
}
