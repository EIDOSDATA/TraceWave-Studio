//! @brief 복소 자료 원문, CSV 열 대응과 읽기 전용 검토 후 명시 등록을 연결한다.

use gpui::{Context, Div, FocusHandle, PathPromptOptions, Role, div, prelude::*};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Error, Project, SelectedCsvColumns, SelectedNetworkFile};
use uuid::Uuid;

use super::{Scope, Tab, action, array, status, table};
use crate::workspace::{Workspace, control};

const ROWS_PER_PAGE: usize = 4;

struct Draft
{
    file: Rc<SelectedNetworkFile>,
    columns: Option<SelectedCsvColumns>,
    review: Value,
    command: Uuid,
    offset: usize,
    mapping_offset: usize,
    invalidated: bool,
}

pub(super) struct ImportView
{
    pending: Option<Uuid>,
    draft: Option<Draft>,
    csv_file: Option<Rc<SelectedNetworkFile>>,
    registered: Option<Value>,
    notice: Option<(String, bool)>,
    file_focus: FocusHandle,
    csv_focus: FocusHandle,
    mapping_focus: FocusHandle,
    open_focus: FocusHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileChoice
{
    Touchstone,
    Csv,
    Columns,
}

enum Chosen
{
    Source(SelectedNetworkFile),
    Columns(SelectedCsvColumns),
}

impl ImportView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {pending:None,draft:None,csv_file:None,registered:None,notice:None,
            file_focus:cx.focus_handle().tab_index(40).tab_stop(true),
            csv_focus:cx.focus_handle().tab_index(41).tab_stop(true),
            mapping_focus:cx.focus_handle().tab_index(42).tab_stop(true),
            open_focus:cx.focus_handle().tab_index(45).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.pending.is_some() || self.draft.is_some() || self.csv_file.is_some()
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let idle = self.pending.is_none();
        let preview = self.draft.as_ref();
        let buttons = div().flex().flex_wrap().gap_2()
            .child(file_control(cx, FileChoice::Touchstone, "touchstone-file", "Touchstone 파일 선택", 40, &self.file_focus, idle))
            .child(file_control(cx, FileChoice::Csv, "csv-file-select", "CSV 파일 선택", 41, &self.csv_focus, idle))
            .when(self.csv_file.is_some(), |row| {
                row.child(file_control(cx, FileChoice::Columns, "csv-columns-select", "CSV 열 대응 선택", 42, &self.mapping_focus, idle))
            })
            .when(idle && preview.is_some_and(|draft| draft.review["can_apply"] == true && !draft.invalidated), |row| {
                row.child(control("touchstone-apply", "검토한 자료 등록", 43).on_click(cx.listener(register)))
            })
            .when(idle && (preview.is_some() || self.csv_file.is_some()), |row| {
                row.child(control("touchstone-reset", "검토 취소", 44).on_click(action(cx, |view, _| {
                    view.import.draft = None;
                    view.import.csv_file = None;
                    view.import.notice = None;
                })))
            })
            .when(idle && self.registered.is_some(), |row| {
                row.child(control("touchstone-open-result", "등록한 결과 열기", 45).track_focus(&self.open_focus).on_click(action(cx, |view, project| {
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
                panel = panel.child(status("touchstone-review", format!("{reviewed} · 입력 개정 {revision}")));
                if let Some(columns) = &draft.columns
                {
                    panel = panel.child(draft.mapping(columns,cx));
                }
                panel = panel.child(draft.samples(cx)).child(draft.conditions());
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
        else if let Some(file) = &self.csv_file
        {
            let (bytes,digest) = file.source();
            panel = panel.child(status("csv-source-file", format!("{} · {bytes}바이트",file.name())))
                .child(status("csv-source-sha256",format!("원문 SHA-256 {digest}")))
                .child(status("csv-await-columns", "검토할 열 대응 JSON 또는 교환 조건 파일을 선택하세요.".to_owned()));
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
        let kind = detail["parameter_kind"].as_str().unwrap_or_default();
        let (magnitude_key, magnitude_label) = if kind == "S" {("magnitude_db","크기 dB")} else {("magnitude","크기")};
        let (scale, frequency) = frequency_unit(detail["frequency_max_hz"].as_f64().unwrap_or_default());
        let end = (self.offset + ROWS_PER_PAGE).min(rows.len());
        let table_rows = rows[self.offset..end].iter().enumerate().map(|(index, row)| {
            let value = |key| row[key].as_f64().map_or("미정".to_owned(), |number| format!("{number:.9}"));
            let hz = row["frequency_hz"].as_f64().unwrap_or_default();
            (format!("touchstone-sample-{}",self.offset + index),vec![
                format!("{:.9}", hz / scale),value("real"),value("imag"),value(magnitude_key),
            ])
        }).collect();
        let frequency_range = format!("{kind}11 검토 표본 {}–{end} / {}개 · 전체 {total}개", self.offset + 1, rows.len());
        div().flex().flex_col().gap_1()
            .child(status("touchstone-sample-count", frequency_range))
            .child(table("touchstone-preview-table", "가져오기 전 복소 표본과 주파수", &[frequency,"실수","허수",magnitude_label], table_rows))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |buttons| buttons.child(control("touchstone-preview-prev", "이전 검토 표본", 46)
                    .on_click(action(cx, |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.offset = draft.offset.saturating_sub(ROWS_PER_PAGE);
                        }
                    }))))
                .when(end < rows.len(), |buttons| buttons.child(control("touchstone-preview-next", "다음 검토 표본", 47)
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

    fn mapping(&self, columns: &SelectedCsvColumns, cx: &mut Context<Workspace>) -> Div
    {
        let (name, values) = columns.description();
        let pairs = array(&values["pairs"]);
        let end = (self.mapping_offset + ROWS_PER_PAGE).min(pairs.len());
        let ignored = array(&values["ignored_columns"]).iter().filter_map(Value::as_u64)
            .map(|column| column.to_string()).collect::<Vec<_>>();
        let ignored = if ignored.is_empty() {"없음".to_owned()} else {ignored.join(", ")};
        let delimiter = match values["delimiter"].as_str()
        {
            Some(";") => "세미콜론",
            Some("\t") => "탭",
            _ => "콤마",
        };
        let header = if values["header"] == true {"있음"} else {"없음"};
        let rows = pairs[self.mapping_offset..end].iter().enumerate().map(|(index,pair)| {
            let port = |key| format!("P{}",pair[key].as_u64().unwrap_or(0) + 1);
            (format!("csv-mapping-pair-{}",self.mapping_offset + index),
                vec![port("row"),port("column"),pair["first_column"].to_string(),pair["second_column"].to_string()])
        }).collect();
        div().flex().flex_col().gap_1()
            .child(status("csv-columns-file", format!("열 대응 {name} · 구분자 {delimiter} · 헤더 {header}")))
            .child(status("csv-columns-detail", format!("주파수 열 {} · 원문 단위 {} · 복소 표현 {} · 무시 열 {ignored}",
                values["frequency_column"],values["frequency_unit"].as_str().unwrap_or_default(),
                values["complex_format"].as_str().unwrap_or_default())))
            .child(status("csv-columns-count", format!("행렬 원소 {}–{end} / {}개 · 열 번호 0부터", self.mapping_offset + 1,pairs.len())))
            .child(table("csv-columns-table","명시한 CSV 열과 포트 대응",&["출력 포트","입력 포트","첫 수치 열","둘째 수치 열"],rows))
            .child(div().flex().gap_2()
                .when(self.mapping_offset > 0, |row| row.child(control("csv-mapping-prev","이전 열 대응",48)
                    .on_click(action(cx, |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.mapping_offset = draft.mapping_offset.saturating_sub(ROWS_PER_PAGE);
                        }
                    }))))
                .when(end < pairs.len(), |row| row.child(control("csv-mapping-next","다음 열 대응",49)
                    .on_click(action(cx, move |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.mapping_offset = end;
                        }
                    })))))
    }
}

fn frequency_unit(max_hz: f64) -> (f64, &'static str)
{
    [(1e9,"주파수 GHz"),(1e6,"주파수 MHz"),(1e3,"주파수 kHz")].into_iter()
        .find(|(scale,_)| max_hz >= *scale).unwrap_or((1.0,"주파수 Hz"))
}

fn file_control(cx: &mut Context<Workspace>, choice: FileChoice, id: &'static str, label: &'static str, index: isize,
    focus: &FocusHandle, active: bool) -> gpui::Stateful<Div>
{
    control(id,label,index).track_focus(focus)
        .when(!active, |button| button.opacity(0.55).tab_stop(false))
        .when(active, |button| button.on_click(cx.listener(move |workspace, _, _, cx| choose_file(workspace,choice,cx))))
}

fn choose_file(workspace: &mut Workspace, choice: FileChoice, cx: &mut Context<Workspace>)
{
    let pending = workspace.update_results(|view, _| {
        if view.import.pending.is_some() || (choice == FileChoice::Columns && view.import.csv_file.is_none())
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
    let prompt = match choice {FileChoice::Touchstone => "Touchstone 원문 선택", FileChoice::Csv => "CSV 원문 선택",
        FileChoice::Columns => "CSV 열 대응 JSON 선택"};
    let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,prompt:Some(prompt.into())});
    cx.spawn(async move |entity, cx| {
        let chosen = match chooser.await
        {
            Ok(Ok(Some(paths))) =>
            {
                let mut paths = paths.into_iter();
                match paths.next()
                {
                    Some(path) if paths.next().is_none() => cx.background_executor().spawn(async move {
                        let opened = if choice == FileChoice::Columns
                        {
                            SelectedCsvColumns::open(path).map(Chosen::Columns)
                        }
                        else
                        {
                            SelectedNetworkFile::open(path).map(Chosen::Source)
                        };
                        opened.map(Some).map_err(|error| error.to_string())
                    }).await,
                    _ => Err("원본 파일 하나를 선택하세요.".to_owned()),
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
                    Ok(Some(Chosen::Source(file))) =>
                    {
                        let file = Rc::new(file);
                        view.import.registered = None;
                        view.import.draft = None;
                        view.import.csv_file = None;
                        if choice == FileChoice::Csv
                        {
                            view.import.csv_file = Some(file);
                        }
                        else
                        {
                            view.import.inspect(project,file,None);
                        }
                    }
                    Ok(Some(Chosen::Columns(columns))) =>
                    {
                        if let Some(file) = view.import.csv_file.clone()
                        {
                            view.import.inspect(project,file,Some(columns));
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

impl ImportView
{
    fn inspect(&mut self, project: &Project, file: Rc<SelectedNetworkFile>, columns: Option<SelectedCsvColumns>)
    {
        let preview = if let Some(columns) = &columns {project.preview_csv_file(&file,columns)}
            else {project.preview_touchstone_file(&file)};
        match preview
        {
            Ok(review) => self.draft = Some(Draft {file, columns, review, command:Uuid::new_v4(),offset:0,mapping_offset:0,invalidated:false}),
            Err(error) => self.notice = Some((error.to_string(), true)),
        }
    }
}

fn register(workspace: &mut Workspace, _: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        if view.import.pending.is_some()
        {
            return None;
        }
        let draft = view.import.draft.as_mut().filter(|draft| !draft.invalidated)?;
        let is_csv = draft.columns.is_some();
        let applied = if let Some(columns) = &draft.columns
        {
            project.apply_csv_review(&draft.file,columns,&draft.review,draft.command)
        }
        else
        {
            project.apply_touchstone_review(&draft.file, &draft.review, draft.command)
        };
        match applied
        {
            Ok(source) =>
            {
                view.import.draft = None;
                view.import.csv_file = None;
                view.import.registered = Some(source);
                let format = if is_csv {"CSV"} else {"Touchstone"};
                view.import.notice = Some((format!("{format} 자료를 새 편집 개정에 등록했습니다."), false));
                Some(view.import.open_focus.clone())
            }
            Err(error) =>
            {
                draft.invalidated = matches!(error, Error::Conflict(_));
                view.import.notice = Some((error.to_string(), true));
                draft.invalidated.then(|| if is_csv {view.import.csv_focus.clone()} else {view.import.file_focus.clone()})
            }
        }
    }).flatten();
    if let Some(focus) = next
    {
        focus.focus(window, cx);
    }
    cx.notify();
}
