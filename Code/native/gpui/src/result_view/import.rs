//! @brief Touchstone 원문 선택, 읽기 전용 검토와 명시 등록을 연결한다.

use gpui::{Context, Div, FocusHandle, PathPromptOptions, Role, div, prelude::*};
use serde_json::Value;
use tracewave_core::{Error, SelectedTouchstone};
use uuid::Uuid;

use super::{Scope, Tab, action, array, status, table};
use crate::workspace::{Workspace, control};

const ROWS_PER_PAGE: usize = 4;

struct Draft
{
    file: SelectedTouchstone,
    review: Value,
    command: Uuid,
    offset: usize,
    invalidated: bool,
}

pub(super) struct ImportView
{
    pending: Option<Uuid>,
    draft: Option<Draft>,
    registered: Option<Value>,
    notice: Option<(String, bool)>,
    file_focus: FocusHandle,
    open_focus: FocusHandle,
}

impl ImportView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {pending:None,draft:None,registered:None,notice:None,
            file_focus:cx.focus_handle().tab_index(40).tab_stop(true),
            open_focus:cx.focus_handle().tab_index(43).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.pending.is_some() || self.draft.is_some()
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let idle = self.pending.is_none();
        let preview = self.draft.as_ref();
        let buttons = div().flex().flex_wrap().gap_2()
            .child(control("touchstone-file", "Touchstone 파일 선택", 40)
                .track_focus(&self.file_focus)
                .when(!idle, |button| button.opacity(0.55).tab_stop(false))
                .when(idle, |button| button.on_click(cx.listener(choose_file))))
            .when(idle && preview.is_some_and(|draft| draft.review["can_apply"] == true && !draft.invalidated), |row| {
                row.child(control("touchstone-apply", "검토한 자료 등록", 41).on_click(cx.listener(register)))
            })
            .when(idle && preview.is_some(), |row| {
                row.child(control("touchstone-reset", "검토 취소", 42).on_click(action(cx, |view, _| {
                    view.import.draft = None;
                    view.import.notice = None;
                })))
            })
            .when(idle && self.registered.is_some(), |row| {
                row.child(control("touchstone-open-result", "등록한 결과 열기", 43).track_focus(&self.open_focus).on_click(action(cx, |view, project| {
                    if let Some(source) = view.import.registered.clone()
                    {
                        view.tab = Tab::Network;
                        view.open_scope(project, Scope::Current);
                        view.select(project, source);
                    }
                })))
            });
        let mut panel = div().flex().flex_col().gap_2().child(buttons)
            .when_some(self.notice.as_ref(), |panel,(message, failed)| {
                panel.child(div().id("touchstone-notice").accessibility_id("touchstone-notice")
                    .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone()))
            });
        if let Some(draft) = preview
        {
            let (bytes, digest) = draft.file.source();
            panel = panel
                .child(status("touchstone-file-info", format!("{} · {bytes}바이트", draft.file.name())))
                .child(status("touchstone-source-hash", format!("원문 SHA-256 {digest}")));
            if draft.review["can_apply"] == true
            {
                let revision = draft.review["revision_id"].as_str().unwrap_or_default();
                let reviewed = if draft.invalidated {"이전 검토 · 다시 선택 필요"} else {"검토 완료"};
                panel = panel.child(status("touchstone-review", format!("{reviewed} · 입력 개정 {revision}")))
                    .child(draft.samples(cx)).child(draft.conditions());
            }
            else
            {
                for (index, issue) in array(&draft.review["issues"]).iter().enumerate()
                {
                    let line = issue["details"]["line"].as_u64().map_or(String::new(), |line| format!(" · {line}행"));
                    let message = format!("{} {}{line}", issue["code"].as_str().unwrap_or_default(),
                        issue["message"].as_str().unwrap_or_default());
                    let id = format!("touchstone-issue-{index}");
                    panel = panel.child(div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message));
                }
            }
        }
        panel
    }
}

impl Draft
{
    fn samples(&self, cx: &mut Context<Workspace>) -> Div
    {
        let detail = &self.review["descriptor"];
        let rows = array(&self.review["page"]["samples"]);
        let total = self.review["page"]["total"].as_u64().unwrap_or(0);
        let (scale, frequency) = frequency_unit(detail["frequency_max_hz"].as_f64().unwrap_or_default());
        let end = (self.offset + ROWS_PER_PAGE).min(rows.len());
        let table_rows = rows[self.offset..end].iter().enumerate().map(|(index, row)| {
            let value = |key| row[key].as_f64().map_or("미정".to_owned(), |number| format!("{number:.9}"));
            let hz = row["frequency_hz"].as_f64().unwrap_or_default();
            (format!("touchstone-sample-{}",self.offset + index),vec![
                format!("{:.9}", hz / scale),value("real"),value("imag"),value("magnitude_db"),
            ])
        }).collect();
        let frequency_range = format!("S11 검토 표본 {}–{end} / {}개 · 전체 {total}개", self.offset + 1, rows.len());
        div().flex().flex_col().gap_1()
            .child(status("touchstone-sample-count", frequency_range))
            .child(table("touchstone-preview-table", "가져오기 전 S11 표본과 주파수", &[frequency,"실수","허수","크기 dB"], table_rows))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |buttons| buttons.child(control("touchstone-preview-prev", "이전 검토 표본", 44)
                    .on_click(action(cx, |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.offset = draft.offset.saturating_sub(ROWS_PER_PAGE);
                        }
                    }))))
                .when(end < rows.len(), |buttons| buttons.child(control("touchstone-preview-next", "다음 검토 표본", 45)
                    .on_click(action(cx, move |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.offset = end;
                        }
                    })))))
    }

    fn conditions(&self) -> Div
    {
        let detail = &self.review["descriptor"];
        let ports = array(&detail["port_ids"]);
        let rows = ports.iter().enumerate().map(|(index, _)| {
            let reference = detail["z0_ohm"][index][0].as_f64().map_or("미정".to_owned(), |value| format!("{value} Ω"));
            (format!("touchstone-port-{index}"), vec![
                format!("P{}",index + 1),detail["port_names"][index].as_str().unwrap_or("미정").to_owned(),
                reference,detail["reference_planes"][index].as_str().unwrap_or("미정").to_owned(),
            ])
        }).collect();
        let wave = detail["wave_definition"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        let phasor = detail["phasor_convention"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        div().flex().flex_col().gap_1()
            .child(status("touchstone-conventions", format!("파 정의 {wave} · 시간 규약 {phasor}")))
            .child(table("touchstone-port-table", "원문 포트 조건", &["순서","기록 이름","Z0","기준면"], rows))
    }
}

fn frequency_unit(max_hz: f64) -> (f64, &'static str)
{
    [(1e9,"주파수 GHz"),(1e6,"주파수 MHz"),(1e3,"주파수 kHz")].into_iter()
        .find(|(scale,_)| max_hz >= *scale).unwrap_or((1.0,"주파수 Hz"))
}

fn choose_file(workspace: &mut Workspace, _: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut Context<Workspace>)
{
    let pending = workspace.update_results(|view, _| {
        if view.import.pending.is_some()
        {
            return None;
        }
        let request = Uuid::new_v4();
        view.import.pending = Some(request);
        view.import.notice = None;
        Some(request)
    }).flatten();
    let Some(request) = pending else
    {
        return;
    };
    cx.notify();
    let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,prompt:Some("Touchstone 원문 선택".into())});
    cx.spawn(async move |entity, cx| {
        let chosen = match chooser.await
        {
            Ok(Ok(Some(paths))) =>
            {
                let mut paths = paths.into_iter();
                match paths.next()
                {
                    Some(path) if paths.next().is_none() => cx.background_executor().spawn(async move {
                        SelectedTouchstone::open(path).map(Some).map_err(|error| error.to_string())
                    }).await,
                    _ => Err("Touchstone 원본 파일 하나를 선택하세요.".to_owned()),
                }
            }
            Ok(Ok(None)) | Err(_) => Ok(None),
            Ok(Err(error)) => Err(format!("원문 선택을 열 수 없습니다. {error}")),
        };
        let _ = entity.update(cx, |workspace, cx| {
            workspace.update_results(|view, project| {
                if view.import.pending != Some(request)
                {
                    return;
                }
                view.import.pending = None;
                match chosen
                {
                    Ok(Some(file)) =>
                    {
                        match project.preview_touchstone_file(&file)
                        {
                            Ok(review) =>
                            {
                                view.import.registered = None;
                                view.import.draft = Some(Draft {file,review,command:Uuid::new_v4(),offset:0,invalidated:false});
                            }
                            Err(error) => view.import.notice = Some((error.to_string(), true)),
                        }
                    }
                    Ok(None) => view.import.notice = Some(("파일 선택을 취소했습니다.".to_owned(), false)),
                    Err(error) => view.import.notice = Some((error, true)),
                }
            });
            cx.notify();
        });
    }).detach();
}

fn register(workspace: &mut Workspace, _: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        if view.import.pending.is_some()
        {
            return None;
        }
        let draft = view.import.draft.as_mut().filter(|draft| !draft.invalidated)?;
        match project.apply_touchstone_review(&draft.file, &draft.review, draft.command)
        {
            Ok(source) =>
            {
                view.import.draft = None;
                view.import.registered = Some(source);
                view.import.notice = Some(("Touchstone 자료를 새 편집 개정에 등록했습니다.".to_owned(), false));
                Some(view.import.open_focus.clone())
            }
            Err(error) =>
            {
                draft.invalidated = matches!(error, Error::Conflict(_));
                view.import.notice = Some((error.to_string(), true));
                draft.invalidated.then(|| view.import.file_focus.clone())
            }
        }
    }).flatten();
    if let Some(focus) = next
    {
        focus.focus(window, cx);
    }
    cx.notify();
}
