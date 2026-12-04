//! @brief 고정 시료·교정 기록의 조건, 첨부와 복소 원본을 표시한다.

use gpui::{Context, Div, FocusHandle, Role, div, prelude::*};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

pub(super) mod editor;
pub(super) mod comparison_report;
mod alignment;

use super::{Scope, Tab, action, action_with_focus, array, source_button, status, table};
use super::comparison::ComparisonView;
use crate::workspace::{Workspace, control};

const RECORDS_PER_PAGE: usize = 4;
const FIELDS_PER_PAGE: usize = 6;
const GROUPS: &[(&str, &str, &str)] = &[
    ("specimen","measurement-specimen","시료"), ("acquisition","measurement-acquisition","취득"),
    ("calibration","measurement-calibration","교정"), ("fixture","measurement-fixture","설치"),
    ("environment","measurement-environment","환경"), ("uncertainty","measurement-uncertainty","불확도"),
    ("processing","measurement-processing","외부 처리"), ("evidence","measurement-evidence","근거"),
    ("diagnostics","measurement-diagnostics","진단"),
];

pub(super) struct MeasurementView
{
    page: Value,
    detail: Value,
    selection: Value,
    group: usize,
    field_offset: usize,
    notice: Option<(String, bool)>,
    previous_records: FocusHandle,
    next_records: FocusHandle,
    previous_fields: FocusHandle,
    next_fields: FocusHandle,
    editor: Option<editor::Draft>,
    alignment: alignment::AlignmentView,
    create_focus: FocusHandle,
    revise_focus: FocusHandle,
    selected_latest: bool,
}

impl MeasurementView
{
    pub(super) fn has_draft(&self) -> bool
    {
        self.editor.is_some() || self.alignment.has_draft()
    }

    pub(super) fn has_import_draft(&self) -> bool
    {
        self.editor.as_ref().is_some_and(editor::Draft::is_import)
    }

    pub(super) fn draft_time(&self) -> Option<&str>
    {
        self.page["form"]["draft_time_utc"].as_str()
    }

    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {page:Value::Null,detail:Value::Null,selection:Value::Null,group:2,field_offset:0,notice:None,
            previous_records:cx.focus_handle().tab_index(44).tab_stop(true),
            next_records:cx.focus_handle().tab_index(45).tab_stop(true),
            previous_fields:cx.focus_handle().tab_index(60).tab_stop(true),
            next_fields:cx.focus_handle().tab_index(61).tab_stop(true),
            editor:None,create_focus:cx.focus_handle().tab_index(47).tab_stop(true),
            alignment:alignment::AlignmentView::new(cx),revise_focus:cx.focus_handle().tab_index(51).tab_stop(true),selected_latest:false}
    }

    pub(super) fn open(&mut self, project: &Project, scope: Scope)
    {
        let revision = match scope
        {
            Scope::Archived {revision, ..} => revision,
            _ => project.head(),
        };
        if self.page["revision_id"] == json!(revision)
        {
            return;
        }
        self.detail = Value::Null;
        self.selection = Value::Null;
        self.selected_latest = false;
        self.notice = None;
        self.alignment.close_history();
        self.read_page(project, revision, 0);
    }

    fn read_page(&mut self, project: &Project, revision: Uuid, offset: usize)
    {
        match project.read_measurement_context(Some(revision), &json!({"offset":offset,"limit":RECORDS_PER_PAGE}), time_utc())
        {
            Ok(result) =>
            {
                self.page = result;
                self.notice = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.notice = Some((error.to_string(), true));
            }
        }
    }

    fn select(&mut self, project: &Project, reference: Value)
    {
        self.detail = Value::Null;
        self.selection = Value::Null;
        self.selected_latest = array(&self.page["items"]).iter()
            .any(|row| row["record_ref"] == reference && row["is_latest"] == true);
        self.notice = None;
        let read = || {
            let id = identity(&reference["id"])?;
            let revision = identity(&reference["revision_id"])?;
            let digest = reference["sha256"].as_str().ok_or(Error::Integrity("측정 기록의 고정 해시가 없습니다."))?;
            project.read_measurement_workbench_record(revision, id, digest, time_utc())
        };
        match read()
        {
            Ok(detail) =>
            {
                if let Some(error) = detail["quantity_inputs_error"].as_str()
                {
                    self.notice = Some((error.to_owned(),true));
                }
                self.detail = detail;
                self.selection = reference;
                self.group = 2;
                self.field_offset = 0;
            }
            Err(error) => self.notice = Some((error.to_string(), true)),
        }
    }

    pub(super) fn render(&self, source: &Value, comparison: &ComparisonView, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2();
        if let Some(draft) = &self.editor
        {
            panel = panel.child(draft.render(source,cx));
        }
        else if let Some(alignment) = self.alignment.render(cx)
        {
            panel = panel.child(alignment);
        }
        else
        {
            if self.can_edit() && source["source"].is_object() && source["pin"].is_object()
            {
                let source = source.clone();
                panel = panel.child(control("measurement-create","선택한 결과에 기록 추가",47)
                    .track_focus(&self.create_focus).on_click(cx.listener(move |workspace, _, window, cx| {
                        editor::begin(workspace, &source, false, window, cx);
                    })));
            }
            if source["source"].is_object() && source["pin"].is_object()
            {
                let source = source.clone();
                panel = panel.child(control("measurement-align-selected","선택한 결과 정렬",48)
                    .on_click(cx.listener(move |workspace, _, window, cx| alignment::begin(workspace,Some(&source),window,cx))));
            }
            let [left, right] = [comparison.captured_record(0), comparison.captured_record(1)];
            if left.is_some() || right.is_some()
            {
                panel = panel.child(status("measurement-comparison-selection", format!("측정 비교 지정 · 기준 A {} · 비교 B {}",
                    left.unwrap_or("측정 기록 미지정"), right.unwrap_or("측정 기록 미지정"))));
            }
            panel = panel.child(self.list(cx));
            if !self.detail.is_null()
            {
                panel = panel.child(self.details(cx));
            }
            panel = panel.child(alignment::list(&self.page["alignments"],cx));
            panel = panel.child(comparison_report::list(&self.page["comparisons"],cx));
        }
        if let Some((notice, failed)) = &self.notice
        {
            panel = panel.child(div().id("measurement-notice").accessibility_id("measurement-notice")
                .role(if *failed {Role::Alert} else {Role::Status}).aria_label(notice.clone()).child(notice.clone()));
        }
        panel
    }

    fn can_edit(&self) -> bool
    {
        self.page["revision_id"].is_string() && self.page["revision_id"] == self.page["current_revision_id"]
    }

    fn list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_1();
        let Some(revision_id) = self.page["revision_id"].as_str() else
        {
            return panel;
        };
        let records = array(&self.page["items"]);
        let selected = if self.page["revision_id"] == self.page["current_revision_id"] {"현재 개정"} else {"과거 개정"};
        let offset = self.page["offset"].as_u64().unwrap_or(0);
        let total = self.page["total"].as_u64().unwrap_or(0);
        panel = panel.child(status("measurement-context-revision", format!("{selected} {revision_id}")));
        if total == 0
        {
            return panel.child(status("measurement-empty", "선택한 개정에 시료·교정 기록이 없습니다.".to_owned()));
        }
        let buttons = records.iter().enumerate().map(|(index, row)| {
            let state = if row["is_latest"] == true {"이 개정의 최신 기록"} else {"이전 기록"};
            let name = row["name"].as_str().unwrap_or("이름 미정");
            let reference = row["record_ref"].clone();
            source_button(format!("measurement-record-{index}"), format!("{name} · {state}"),index + 15,self.selection == reference)
                .on_click(action(cx, move |view, project| view.measurement.select(project, reference.clone())))
        });
        let revision = Uuid::parse_str(revision_id).ok();
        panel.child(div().flex().flex_wrap().gap_2().children(buttons))
            .child(status("measurement-list-page", format!("기록 {}–{} / {total}건", offset + 1, offset + records.len() as u64)))
            .child(div().flex().gap_2()
                .when(offset > 0, |bar| bar.child(control("measurement-previous-records","이전 기록 목록", 44)
                    .track_focus(&self.previous_records).on_click(action_with_focus(cx, move |view, project| {
                        let revision = revision?;
                        let offset = (offset as usize).saturating_sub(RECORDS_PER_PAGE);
                        view.measurement.read_page(project, revision, offset);
                        (offset == 0).then(|| view.measurement.next_records.clone())
                    }))))
                .when_some(self.page["next_offset"].as_u64(), |bar, next| bar.child(control("measurement-next-records","다음 기록 목록",45)
                    .track_focus(&self.next_records).on_click(action_with_focus(cx, move |view, project| {
                        let revision = revision?;
                        view.measurement.read_page(project, revision, next as usize);
                        view.measurement.page["next_offset"].is_null().then(|| view.measurement.previous_records.clone())
                    })))))
    }

    fn details(&self, cx: &mut Context<Workspace>) -> Div
    {
        let summary = &self.detail["summary"];
        let classification = match summary["data_class"].as_str()
        {
            Some("synthetic_fixture") => "합성 검증 자료",
            Some("measurement") => "사용자 제출 측정 자료",
            _ => "자료 분류 미정",
        };
        let assessment = match summary["context_status"].as_str()
        {
            Some("recorded") => "조건 기록 있음",
            Some("incompatible_scope") => "교정 범위 또는 기준면 차이",
            _ => "일부 조건 미정",
        };
        let source = self.detail["source"].clone();
        let pin = self.detail["pin"].clone();
        let name = summary["name"].as_str().unwrap_or_default();
        let revision = self.selection["revision_id"].as_str().unwrap_or_default();
        let group_buttons = GROUPS.iter().enumerate().map(|(index, (_, id, label))| {
            control(id, label, 52 + index as isize).aria_selected(self.group == index).on_click(action(cx, move |view, _| {
                view.measurement.group = index;
                view.measurement.field_offset = 0;
            }))
        }).collect::<Vec<_>>();
        let mut detail = div().flex().flex_col().gap_2()
            .child(status("measurement-selected", format!("{name} · {classification} · {assessment}")))
            .child(status("measurement-record-revision", format!("기록 생성 개정 {revision}")))
            .child(div().flex().gap_2().child(control("measurement-open-network","고정 결과 열기", 50)
                .on_click(action(cx, move |view, project| {
                    view.tab = Tab::Network;
                    view.select(project, source.clone());
                    if view.detail["pin"] != pin && view.error.is_none()
                    {
                        view.detail = Value::Null;
                        view.network.reset();
                        view.error = Some("시료 기록에 고정한 결과와 현재 읽은 원문의 해시가 다릅니다.".to_owned());
                    }
                })))
                .when(self.can_edit() && self.selected_latest, |bar| bar.child(control("measurement-revise","시료·교정 기록 수정",51)
                    .track_focus(&self.revise_focus).on_click(cx.listener(|workspace, _, window, cx| {
                        editor::begin(workspace, &Value::Null, true, window, cx);
                    }))))
                .child(control("measurement-align-record","이 측정 기록의 결과 정렬",61)
                    .on_click(cx.listener(|workspace, _, window, cx| alignment::begin(workspace,None,window,cx)))))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("measurement-compare-a", "측정 기록을 기준 A로 지정", 62).on_click(action(cx, |view, _| {
                    view.comparison.capture_record(0, &view.measurement.detail);
                })))
                .child(control("measurement-compare-b", "측정 기록을 비교 B로 지정", 63).on_click(action(cx, |view, _| {
                    view.comparison.capture_record(1, &view.measurement.detail);
                }))))
            .child(div().id("measurement-field-groups").flex().flex_wrap().gap_2().children(group_buttons));
        let group = GROUPS[self.group].0;
        if group == "evidence"
        {
            detail = detail.child(self.evidence(cx));
        }
        else if group == "diagnostics"
        {
            detail = detail.child(self.diagnostics());
        }
        else if group == "uncertainty"
        {
            detail = detail.child(editor::uncertainty::read(&self.detail));
        }
        else if group == "processing"
        {
            detail = detail.child(editor::processing::read(&self.detail));
        }
        else
        {
            detail = detail.child(self.fields(group, cx));
        }
        detail
    }

    fn fields(&self, group: &str, cx: &mut Context<Workspace>) -> Div
    {
        let path_prefix = format!("{group}.");
        let fields = array(&self.detail["form"]["fields"]).iter()
            .filter(|field| field["path"].as_str().is_some_and(|path| path.starts_with(&path_prefix)))
            .collect::<Vec<_>>();
        let end = (self.field_offset + FIELDS_PER_PAGE).min(fields.len());
        let total = fields.len();
        let rows = fields[self.field_offset..end].iter().enumerate().map(|(index, field)| {
            let name = field["label"].as_str().unwrap_or("항목 미정").to_owned();
            let path = field["path"].as_str().unwrap_or_default();
            let original = submitted_quantity(&self.detail,path);
            (format!("measurement-field-{}", self.field_offset + index),
                vec![name, self.field_value(field), evidence_text(&field["original"]["evidence"]).to_owned(), quantity_text(original)])
        }).collect();
        div().flex().flex_col().gap_1()
            .child(table("measurement-fields","시료 또는 교정의 원래 조건",&["항목","기록 값","근거","원래 수량 입력"],rows))
            .child(div().flex().gap_2()
                .when(self.field_offset > 0, |bar| bar.child(control("measurement-previous-fields","이전 조건",60)
                    .track_focus(&self.previous_fields).on_click(action_with_focus(cx, |view, _| {
                        view.measurement.field_offset = view.measurement.field_offset.saturating_sub(FIELDS_PER_PAGE);
                        (view.measurement.field_offset == 0).then(|| view.measurement.next_fields.clone())
                    }))))
                .when(end < total, |bar| bar.child(control("measurement-next-fields","다음 조건",61)
                    .track_focus(&self.next_fields).on_click(action_with_focus(cx, move |view, _| {
                        view.measurement.field_offset = end;
                        (end + FIELDS_PER_PAGE >= total).then(|| view.measurement.previous_fields.clone())
                    })))))
    }

    fn field_value(&self, field: &Value) -> String
    {
        let value = &field["value"];
        if value.is_null()
        {
            return "미정".to_owned();
        }
        let descriptor = &self.detail["descriptor"];
        match field["kind"].as_str()
        {
            Some("frequency_range") =>
            {
                let range = &field["range_display"];
                format!("{}–{} {}", range["start"]["text"].as_str().unwrap_or_default(),
                    range["stop"]["text"].as_str().unwrap_or_default(),field["unit"].as_str().unwrap_or_default())
            }
            Some("ports") => array(value).iter().map(|id| port_label(descriptor, id)).collect::<Vec<_>>().join(", "),
            Some("port_planes") => array(value).iter().map(|item| format!("{} · {}", port_label(descriptor,&item["port_id"]),
                item["reference_plane"].as_str().unwrap_or("미정"))).collect::<Vec<_>>().join(", "),
            Some("artifacts") =>
            {
                let attachments = array(&self.detail["record"]["attachments"]);
                array(value).iter().map(|reference| attachments.iter().find(|item| item["artifact"] == *reference)
                    .and_then(|item| item["name"].as_str()).unwrap_or("보존 원문")).collect::<Vec<_>>().join(", ")
            }
            Some("texts") => array(value).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
            Some("json") => value.to_string(),
            _ => match (field["text"].as_str(), field["unit"].as_str())
            {
                (Some(text), Some(unit)) => format!("{text} {unit}"),
                (Some(text), _) => text.to_owned(),
                _ => value.to_string(),
            },
        }
    }

    fn evidence(&self, cx: &mut Context<Workspace>) -> Div
    {
        let attachments = array(&self.detail["record"]["attachments"]);
        let mut panel = div().flex().flex_col().gap_2();
        if attachments.is_empty()
        {
            panel = panel.child(status("measurement-evidence-empty", "연결된 첨부가 없습니다.".to_owned()));
        }
        for (index, attachment) in attachments.iter().enumerate()
        {
            let id = match identity(&attachment["id"])
            {
                Ok(id) => id,
                Err(_) => continue,
            };
            let title = attachment["name"].as_str().unwrap_or("첨부");
            let size = attachment["artifact"]["bytes"].as_u64().unwrap_or(0);
            let digest = attachment["artifact"]["sha256"].as_str().unwrap_or_default();
            let label = format!("{title} · {size}바이트 · 원문 확인");
            panel = panel.child(source_button(format!("measurement-attachment-{index}"),label, index + 42,false)
                .on_click(action(cx, move |view, project| {
                    view.measurement.notice = Some(match project.read_measurement_attachment(id, &json!({"offset":0,"limit":1}))
                    {
                        Ok(verified) => (format!("{} 원문 SHA-256을 확인했습니다.",verified["name"].as_str().unwrap_or("첨부")),false),
                        Err(error) => (error.to_string(),true),
                    });
                }))).child(status(format!("measurement-attachment-digest-{index}"),format!("SHA-256 {digest}")));
        }
        panel
    }

    fn diagnostics(&self) -> Div
    {
        let rows = array(&self.detail["context_assessment"]["diagnostics"]);
        div().flex().flex_col().gap_1().child(table("measurement-diagnostics-table", "조건의 범위와 제출 근거",
            &["필드","확인 내용"],rows.iter().enumerate().map(|(index, item)| (format!("measurement-diagnostic-{index}"),
                vec![item["field_path"].as_str().unwrap_or_default().to_owned(),item["message"].as_str().unwrap_or_default().to_owned()])).collect()))
    }
}

fn time_utc() -> i64
{
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok()).ok_or(Error::Integrity("측정 기록의 식별자가 없습니다."))
}

fn evidence_text(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("planned") => "계획",
        Some("declared") => "명시",
        Some("reported") => "제출 근거",
        _ => "미정",
    }
}

fn submitted_quantity<'a>(record: &'a Value, path: &str) -> &'a Value
{
    record["quantity_inputs"].get(path)
        .unwrap_or(&record["original_input"]["parameters"]["changes"]["quantities"][path])
}

fn quantity_text(input: &Value) -> String
{
    let render = |item: &Value| {
        item["text"].as_str().map(|text| format!("{} {}",text,item["unit"].as_str().unwrap_or_default()))
    };
    if let (Some(start), Some(stop)) = (render(&input["start"]),render(&input["stop"]))
    {
        return format!("{start}–{stop}");
    }
    render(input).unwrap_or_else(|| "—".to_owned())
}

fn port_label(descriptor: &Value, id: &Value) -> String
{
    array(&descriptor["port_ids"]).iter().position(|port| port == id).map_or_else(|| "미정".to_owned(), |index| {
        descriptor["port_names"][index].as_str().map_or_else(|| format!("자료 포트 {}", index + 1), str::to_owned)
    })
}
