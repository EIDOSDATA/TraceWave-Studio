//! @brief 외부 물체 목록, 배치 입력과 변경 사유를 개정별로 비교한다.

use super::model::{FLAGS, POSE, em_status, field, rows};
use super::{Departure, PartEditor, Workspace, label, named_control, section_title};
use gpui::{Context, Div, div, prelude::*, px, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 각 영역은 폭이 좁아지면 세로로 전환할 수 있다.
pub(super) fn panel() -> Div
{
    div().flex().flex_col().min_w_0().gap_2().border_1().border_color(rgb(0xd0d8e3))
        .bg(rgb(0xffffff)).p_3().rounded(px(4.))
}

/// @brief 시나리오와 종류는 원본의 표시 이름을 이용한다.
fn choice(report: &Value, key: &str) -> String
{
    let selected = field(report, key);
    rows(&selected["choices"]).iter().find(|row| row["value"] == selected["value"])
        .and_then(|row| row["label"].as_str()).unwrap_or("미정").to_owned()
}

/// @brief 확정하지 않은 수량은 0과 구별한다.
pub(super) fn number(report: &Value, key: &str) -> String
{
    let original = field(report, key);
    let value = original["value"].as_str().filter(|value| !value.is_empty()).unwrap_or("미정");
    match original["original"]["parameter_id"].as_str()
    {
        Some(id) => format!("{value} · 매개변수 {id}"),
        None => value.to_owned(),
    }
}

/// @brief 표시와 해석 요청의 독립된 상태를 읽는다.
pub(super) fn state(enabled: bool) -> &'static str
{
    if enabled
    {
        "켜짐"
    }
    else
    {
        "꺼짐"
    }
}

impl PartEditor
{
    /// @brief 같은 이름이 있어도 실제 선택은 영구 ID를 기준으로 한다.
    pub(super) fn object_name(&self) -> &str
    {
        field(&self.source.report, "name")["value"].as_str().unwrap_or("이름 미정")
    }

    /// @brief 원본의 시나리오, 물체 종류와 출처를 선택 목록과 함께 표시한다.
    pub(super) fn records(&self, cx: &mut Context<Workspace>) -> Div
    {
        let report = &self.source.report;
        let mut list = panel().child(section_title("저장한 외부 물체"));
        if self.review.is_none()
        {
            for (index, (record, target)) in rows(&report["records"]["part"]).iter()
                .zip(&self.record_targets).enumerate()
            {
                let Some(id) = record["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else
                {
                    continue;
                };
                let title = record["name"].as_str().unwrap_or("이름 미정");
                let current = self.source.id == Some(id);
                let selected = if current
                {
                    " · 선택됨"
                }
                else
                {
                    ""
                };
                let button = named_control(format!("part-record-{id}"),
                    format!("{title} · {:.8}{selected}", id.to_string()), index as isize + 1)
                    .track_focus(&target.focus).w_full()
                    .aria_label(format!("{title} · {id}{selected}"))
                    .when(current, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        workspace.leave_part(Departure::Select(id), window, cx);
                    }));
                list = list.child(target.track(&self.scroll, button).w_full());
            }
        }
        let Some(id) = self.source.id else
        {
            list = list.child(label("part-empty", "이 개정에 저장된 외부 물체가 없습니다.".to_owned()));
            let scenarios = rows(&report["records"]["scenario"]);
            if scenarios.is_empty()
            {
                return list.child(label("part-first-scenario",
                    "새 STEP 가져오기를 누르면 먼저 설치 시나리오를 추가합니다.".to_owned()));
            }
            return list.children(scenarios.iter().enumerate().map(|(index, row)|
            {
                let name = row["name"].as_str().unwrap_or("이름 미정");
                let id = row["id"].as_str().unwrap_or("ID 미정");
                label(format!("part-scenario-option-{index}"), format!("배치 가능  {name} · {id}"))
            }));
        };
        list = list.child(section_title("선택한 물체"))
            .child(label("part-object", self.object_name().to_owned()))
            .child(label("part-id", id.to_string()))
            .child(label("part-kind", choice(report, "kind")))
            .child(label("part-scenario", format!("설치 환경  {}", choice(report, "scenario_id"))))
            .child(label("part-material", format!("재료  {}", choice(report, "material_id"))));
        for (key, name) in [("width", "폭"), ("height", "길이"), ("depth", "높이")]
        {
            list = list.child(label(format!("part-{key}"), format!("{name} (mm)  {}", number(report, key))));
        }
        list = list.child(section_title("원본 출처와 사유"));
        let references = rows(&report["source_refs"]);
        if references.is_empty()
        {
            list = list.child(label("part-no-source", "등록한 출처 없음".to_owned()));
        }
        for (index, reference) in references.iter().enumerate()
        {
            list = list.child(label(format!("part-source-{index}"),
                reference.as_str().map_or_else(|| reference.to_string(), str::to_owned)));
        }
        list
    }

    /// @brief 표시와 내보내기는 독립적으로 바꾸며 해석기가 지원하지 않는 요청도 구별한다.
    pub(super) fn inputs(&self, paired: bool, cx: &mut Context<Workspace>) -> Div
    {
        let mut form = panel().child(section_title("위치와 회전"))
            .child(label("part-units", "미정은 빈칸 또는 - 로 입력합니다.".to_owned()));
        let mut coordinates = div().w_full().min_w_0().gap_2()
            .when(paired, |grid| grid.grid().grid_cols(2))
            .when(!paired, |grid| grid.flex().flex_col());
        for (index, (key, _)) in POSE.iter().enumerate()
        {
            coordinates = coordinates.child(div().min_w_0().flex().flex_col().gap_1()
                .child(self.draft.pose[index].row())
                .child(label(format!("part-label-{key}"),
                    format!("저장값 {}", number(&self.source.report, key)))));
        }
        form = form.child(coordinates).child(section_title("표시와 포함 범위"));
        let draft = self.draft.id();
        let mut flags = div().flex().flex_wrap().gap_1();
        for (index, (key, title)) in FLAGS.iter().enumerate()
        {
            let enabled = self.draft.flags[index];
            let target = &self.draft.switches[index];
            let button = named_control(format!("part-{key}"), format!("{title} · {}", state(enabled)), 24 + index as isize)
                .track_focus(&target.focus)
                .when(enabled, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    if let Some(editor) = &mut workspace.part_editor
                        && editor.draft.id() == draft && editor.import.is_none()
                        && editor.review.is_none() && editor.departure.is_none()
                    {
                        editor.draft.flags[index] = !editor.draft.flags[index];
                        editor.error = None;
                        cx.notify();
                    }
                }));
            flags = flags.child(target.track(&self.scroll, button));
        }
        form.child(flags)
            .child(label("part-em-original", format!("저장값  {}", em_status(&self.source.report))))
            .when(self.draft.flags[2] && self.source.report["step"].is_object(), |panel| panel
                .child(label("part-em-warning", "외부 STEP의 해석 포함 요청은 현재 해석기에서 지원하지 않습니다. 이 물체를 계산에서 제외하려면 ‘해석 포함’을 끄세요. 화면 표시와 STEP 출력 설정은 유지됩니다.".to_owned())
                    .text_color(rgb(0x895100))))
            .child(self.draft.reason.row())
    }

    /// @brief 적용 후에는 검토용 임시 값 대신 실제 개정에서 다시 읽은 값을 제시한다.
    pub(super) fn comparison(&self) -> Div
    {
        let before = &self.source.report;
        let after = if self.applied.is_some()
        {
            self.published.as_ref()
        }
        else
        {
            self.review.as_ref().map(|review| &review.report)
        };
        let Some(after) = after else
        {
            return panel().child(section_title("적용한 개정을 다시 읽지 못했습니다"));
        };
        let mut summary = panel().child(section_title("저장값과 변경값"));
        for (key, title) in POSE
        {
            let previous = number(before, key);
            let next = number(after, key);
            summary = summary.child(label(format!("part-compare-{key}"), format!("{title}   {previous} → {next}")));
        }
        for (key, title) in FLAGS
        {
            let previous = state(field(before, key)["value"] == true);
            let next = state(field(after, key)["value"] == true);
            summary = summary.child(label(format!("part-compare-{key}"), format!("{title}   {previous} → {next}")));
        }
        summary.child(label("part-em-result", em_status(after).to_owned()))
            .when_some(self.review.as_ref(), |panel, review| panel
                .child(label("part-review-reason", format!("변경 사유  {}", review.fields.reason))))
    }
}
