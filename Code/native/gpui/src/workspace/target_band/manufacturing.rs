//! @brief 저장 제조 규칙의 버전, 한계, 연결 목표와 출처를 같은 개정에서 조회한다.

use super::{Workspace, control, field, label, project_choices, rows, section_title, source_status, text, uuid};
use super::target_constraints::number;
use crate::workspace::{FocusTarget, named_control_frame, navigation_control};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use uuid::Uuid;

mod check;
mod editor;
mod inspection;
mod issues;
mod unit;
use check::Verification;
use editor::Draft;
use issues::Issues;
use unit::UnitDraft;

struct Applied
{
    revision: Uuid,
    record: Uuid,
    limit: Option<String>,
}

pub(super) struct Manufacturing
{
    report: Value,
    selected: Option<Uuid>,
    limit: Option<String>,
    back: FocusHandle,
    new_focus: FocusHandle,
    edit_focus: FocusHandle,
    unit_focus: FocusTarget,
    limit_focus: [FocusTarget; 6],
    draft: Option<Draft>,
    unit: Option<UnitDraft>,
    pending: Option<Applied>,
    verification: Verification,
    issues: Issues,
    error: Option<String>,
}

impl Manufacturing
{
    /// @brief 연결 목표에서 진입하면 해당 제조 규칙의 검사 이력을 먼저 연다.
    fn new(project: &tracewave_core::Project, report: Value, preferred: Option<Uuid>, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let records = rows(&report["records"]);
        let selected = preferred.filter(|id| records.iter().any(|row| uuid(&row["id"]) == Some(*id)))
            .or_else(|| records.first().and_then(|row| uuid(&row["id"])));
        Self { report, selected, limit: None, back: cx.focus_handle().tab_index(65).tab_stop(true),
            new_focus: cx.focus_handle().tab_index(66).tab_stop(true), edit_focus: cx.focus_handle().tab_index(67).tab_stop(true),
            unit_focus: FocusTarget::new(88, window, cx),
            limit_focus: std::array::from_fn(|index| FocusTarget::new(82 + index as isize, window, cx)),
            draft: None, unit: None, pending: None, verification: Verification::new(project, selected, ScrollAnchor::for_handle(scroll.clone()), cx),
            issues: Issues::new(cx), error: None }
    }

    /// @brief 창 너비와 편집 상태에 따라 저장 자료와 검사 원문을 배치한다.
    pub(super) fn render(&self, from_constraints: bool, clean: bool, width: gpui::Pixels, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        if let Some(unit) = &self.unit
        {
            return unit.render(self.error.as_deref(), cx);
        }
        let back = if from_constraints
        {
            "기판 제약으로 돌아가기"
        }
        else
        {
            "목표로 돌아가기"
        };
        let records = rows(&self.report["records"]);
        let panel = div().w_full().flex().flex_col().gap_2().child(section_title("제조 규칙"))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.pending.is_none(), |row| row.child(control("manufacturing-rules-back", back, 65).track_focus(&self.back)
                    .on_click(cx.listener(|view, _, window, cx| view.close_manufacturing_rules(window, cx)))))
                .when(clean && self.pending.is_none(), |row| row
                    .child(control("manufacturing-rules-new", "새 제조 규칙", 66).track_focus(&self.new_focus)
                        .on_click(cx.listener(|view, _, window, cx| view.begin_manufacturing_draft(true, window, cx))))
                    .when(self.selected.is_some(), |row| row.child(control("manufacturing-rules-edit", "선택한 제조 규칙 편집", 67)
                        .track_focus(&self.edit_focus)
                        .on_click(cx.listener(|view, _, window, cx| view.begin_manufacturing_draft(false, window, cx)))))))
            .child(label("manufacturing-rules-revision", format!("저장 개정 {}", text(&self.report["revision_id"]))))
            .when_some(self.pending.as_ref(), |panel, pending| panel.child(label("manufacturing-rule-pending",
                format!("적용한 미저장 개정 {}", pending.revision))))
            .when_some(self.error.as_deref(), |panel, error| panel.child(div().id("manufacturing-rules-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())));

        if records.is_empty()
        {
            return panel.child(label("manufacturing-rules-empty", "저장 개정에 제조 규칙이 없습니다.".to_owned()));
        }

        let profiles = div().id("manufacturing-rules-list").accessibility_id("manufacturing-rules-list")
            .role(Role::Group).aria_label("저장 제조 규칙").flex().flex_wrap().gap_2()
            .children(records.iter().enumerate().filter_map(|(index, record)| {
                let id = uuid(&record["id"])?;
                let name = text(&record["name"]);
                let version = text(&record["version"]);
                let active = self.selected == Some(id);
                Some(navigation_control(format!("manufacturing-rule-{id}"), &format!("{name} · {version}"), 69 + index as isize, active)
                    .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_rule(id, cx))))
            }));
        let clean = clean && self.pending.is_none();
        let panel = panel.child(profiles)
            .child(label("manufacturing-review-scope",
                "기본 DRC는 지정한 한계만 검사합니다. 제조 승인과 RF 성능은 별도 검증이 필요합니다.".to_owned())
                .bg(rgb(0xfff7e7)).text_color(rgb(0x7c460b)).p_2())
            .child(self.verification.render(self.selected, &self.report["revision_id"], clean, cx));
        let record = records.iter().find(|record| uuid(&record["id"]) == self.selected);
        panel.when_some(record, |panel, record| panel.child(self.selected_record(record, clean, width, cx)))
    }

    /// @brief 좁은 창에서는 긴 출처 목록보다 검사 상세가 먼저 오도록 한계 표 바로 뒤에 둔다.
    fn selected_record(&self, record: &Value, clean: bool, width: gpui::Pixels, cx: &mut Context<Workspace>) -> Div
    {
        let fields = &record["fields"];
        let report = self.verification.current(self.selected, &self.report["revision_id"], clean);
        let limits = rows(fields).iter().filter_map(|descriptor| descriptor["key"].as_str()?.strip_suffix(".value")
            .map(|key| Limit::read(fields, descriptor, key))).collect::<Vec<_>>();
        let picked = self.selected_key();
        let selected = limits.iter().find(|limit| Some(limit.key) == picked);
        let table = div().id("manufacturing-limits").accessibility_id("manufacturing-limits")
            .role(Role::Group).aria_label("저장 제조 한계").min_w_0().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().gap_2().items_center().child(section_title("현재 저장한 제조 규칙"))
                .when_some(selected, |panel, limit|
                {
                    panel.when(clean && project_choices(fields, &format!("{}.unit", limit.key)).count() > 1, |panel|
                    {
                        let key = limit.key.to_owned();
                        panel.child(self.unit_focus.track(control("manufacturing-limit-change-unit", "선택한 한계 표시 단위 변경", 88)
                            .on_click(cx.listener(move |view, _, window, cx| view.begin_manufacturing_unit(&key, window, cx)))))
                    })
                }))
            .child(columns(["항목", "한계", "단위", "근거 상태", "현재 판정"]).px_2().bg(rgb(0xe3ebf4)))
            .children(limits.iter().enumerate().map(|(index, limit)| {
                let active = Some(limit.key) == picked;
                let key = limit.key.to_owned();
                let verdict = self.verification.table_status(report, limit.key, limit.verdict);
                let caption = if verdict == "적용 안 함" && limit.verdict == "적용 안 함"
                {
                    format!("{} · {} · {}", limit.title, limit.source, verdict)
                }
                else
                {
                    format!("{} · {} {} · {} · {}", limit.title, limit.value, limit.unit, limit.source, verdict)
                };
                let action = named_control_frame(format!("manufacturing-limit-{}", limit.key), caption.clone(), 82 + index as isize)
                    .when(active, |button| button.aria_label(format!("{caption} · 선택됨")).bg(rgb(0xdceaf8)))
                    .child(columns([limit.title, &limit.value, limit.unit, limit.source, verdict]))
                    .on_click(cx.listener(move |view, _, window, cx| view.select_manufacturing_limit(&key, Some(index), window, cx)));
                match self.limit_focus.get(index)
                {
                    Some(focus) => focus.track(action),
                    None => div().child(action),
                }
            }));
        let targets = rows(&record["targets"]);
        let details = div().min_w_0().flex().flex_col().gap_2().p_2()
            .border_1().border_color(rgb(0xd0d8e3)).child(section_title(text(&record["name"]).to_owned()))
            .child(label("manufacturing-rule-version", format!("자료 개정 · {}", text(&record["version"]))))
            .child(label("manufacturing-rule-id", format!("규칙 ID · {}", text(&record["id"]))))
            .when(!targets.is_empty(), |panel| panel.child(section_title("연결한 목표"))
                .children(targets.iter().enumerate().map(|(index, target)| {
                    label(format!("manufacturing-rule-target-{index}"), format!("{} · {}", text(&target["name"]), text(&target["id"])))
                })))
            .child(sources(field(fields, "source_refs"), "제조 규칙 출처", "manufacturing-rule-source"))
            .when_some(selected, |panel, limit| {
                panel.child(section_title(format!("{} 출처", limit.title)))
                    .child(sources(limit.sources, "", "manufacturing-limit-source"))
                    .when(!limit.note.is_empty(), |panel| panel.child(label("manufacturing-limit-note", limit.note.to_owned())))
            });

        let result = picked.zip(self.verification.recorded(self.selected)).map(|(key, (stored, profile))|
        {
            self.inspection(stored, profile, key, report.is_some(), cx)
        });
        if width < px(1080.)
        {
            return div().flex().flex_col().gap_3().child(table)
                .when_some(result, |panel, result| panel.child(result.flex_basis(gpui::auto()).flex_none()))
                .child(details);
        }
        let saved = div().min_w_0().flex_basis(px(580.)).flex_grow(3.).flex().flex_col().gap_2().child(table).child(details);
        div().flex().flex_wrap().gap_3().items_start().child(saved).children(result)
    }
}

struct Limit<'a>
{
    key: &'a str,
    title: &'a str,
    value: String,
    unit: &'a str,
    source: &'a str,
    verdict: &'static str,
    sources: &'a Value,
    note: &'a str,
}

impl<'a> Limit<'a>
{
    fn read(fields: &'a Value, descriptor: &'a Value, key: &'a str) -> Self
    {
        let mode = text(field(fields, &format!("{key}.mode")));
        let sources = field(fields, &format!("{key}.source_refs"));
        let source = if rows(sources).is_empty()
        {
            "미지정"
        }
        else
        {
            "출처 있음"
        };
        let (value, source, verdict) = match mode
        {
            "value" =>
            {
                let original = text(&descriptor["value"]);
                let value = original.parse::<f64>().map_or_else(|_| original.to_owned(), |value| {
                    number(&json!(value), "").trim_end().to_owned()
                });
                (value, source_status(text(field(fields, &format!("{key}.status")))), "미평가")
            }
            "not_applicable" => ("—".to_owned(), source, "적용 안 함"),
            _ => ("미정".to_owned(), source, "미평가"),
        };
        let unit = match text(field(fields, &format!("{key}.unit")))
        {
            "1" => "무차원",
            unit => unit,
        };
        Self { key, title: text(&descriptor["label"]), value, unit, source, verdict,
            sources, note: field(fields, &format!("{key}.display_note")).as_str().unwrap_or_default() }
    }
}

/// @brief 판정은 색과 문자로 함께 구별하고 표 머리글은 같은 열 너비로 정렬한다.
fn columns(values: [&str; 5]) -> Div
{
    div().flex().gap_2().children(values.into_iter().zip([2.2, 0.95, 0.65, 0.85, 1.0]).enumerate().map(|(index, (value, weight))|
    {
        let cell = div().flex_basis(px(0.)).flex_grow(weight).min_w_0().p_1().child(value.to_owned());
        if index != 4
        {
            return cell;
        }
        match value
        {
            "위반" | "확인 불가" => cell.text_color(rgb(0x962715)),
            "미평가" => cell.text_color(rgb(0x784000)),
            "만족" => cell.text_color(rgb(0x146138)),
            _ => cell,
        }
    }))
}

fn sources(values: &Value, title: &str, prefix: &str) -> Div
{
    let values = rows(values);
    div().flex().flex_col().gap_1().when(!title.is_empty(), |panel| panel.child(section_title(title.to_owned())))
        .when(values.is_empty(), |panel| panel.child(label(format!("{prefix}-empty"), "저장 출처가 없습니다.".to_owned())))
        .children(values.iter().enumerate().filter_map(|(index, source)| {
            Some(label(format!("{prefix}-{index}"), source.as_str()?.to_owned()))
        }))
}

impl Workspace
{
    pub(super) fn open_manufacturing_rules(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            let preferred = band.constraints.as_ref().and_then(|constraints| constraints.linked_manufacturing());
            match self.project.desktop_saved_manufacturing(self.project.saved_revision())
            {
                Ok(report) =>
                {
                    let view = Manufacturing::new(&self.project, report, preferred, &self.scroll, window, cx);
                    view.back.focus(window, cx);
                    band.manufacturing = Some(view);
                    band.edit_error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) =>
                {
                    if let Some(constraints) = &mut band.constraints
                    {
                        constraints.set_error(error.to_string());
                    }
                    else
                    {
                        band.edit_error = Some(error.to_string());
                    }
                }
            }
            cx.notify();
        }
    }

    fn close_manufacturing_rules(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            band.manufacturing = None;
            let focus = band.constraints.as_ref().map_or(&band.manufacturing_focus, |constraints| constraints.manufacturing_focus());
            focus.focus(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    fn select_manufacturing_rule(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && rows(&view.report["records"]).iter().any(|row| uuid(&row["id"]) == Some(id))
        {
            view.selected = Some(id);
            view.limit = None;
            view.verification.refresh(&self.project, view.selected);
            view.issues.reset();
            view.error = None;
            cx.notify();
        }
    }

    /// @brief 추가 검사와 달리 실제 한계 행은 창 크기에 관계없이 선택한 항목부터 드러낸다.
    fn select_manufacturing_limit(&mut self, key: &str, position: Option<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            view.limit = Some(key.to_owned());
            view.issues.reset();
            if let Some(focus) = position.and_then(|index| view.limit_focus.get(index))
            {
                focus.focus_after_layout(&self.scroll, window, cx);
            }
            else if view.verification.recorded(view.selected).is_some()
            {
                view.verification.reveal(window, cx);
            }
            cx.notify();
        }
    }
}
