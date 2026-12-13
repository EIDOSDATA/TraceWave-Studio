//! @brief 포트별 정합 선로와 분산표 원문을 변환 검토 입력으로 만든다.

use gpui::{App, ClickEvent, Context, Div, PathPromptOptions, ScrollHandle, Window, div, prelude::*};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use tracewave_core::{Error, Result};
use uuid::Uuid;

use super::{Input, Workspace, action, array, control, status, text};

const MAX_TABLE: u64 = 512 * 1024;

pub(super) struct Plane
{
    lines: Vec<Input>,
    has_named_mode: bool,
    has_te10: bool,
    mode_table: Option<Table>,
    pending: Option<Uuid>,
}

struct Table
{
    name: String,
    rows: String,
}

impl Plane
{
    pub(super) fn new(detail: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let descriptor = &detail["descriptor"];
        let lines = array(&descriptor["port_ids"]).iter().enumerate().map(|(index,_)| {
            Input::new(format!("network-transform-line-{index}"),
                format!("포트 {} · {} · {}",index+1,text(&descriptor["port_names"][index]),text(&descriptor["port_modes"][index])),
                String::new(),70 + index as isize,scroll,window,cx)
        }).collect();
        let has_named_mode = array(&descriptor["port_modes"]).iter().filter_map(Value::as_str).any(|value| value.starts_with("mode:"));
        let has_te10 = array(&descriptor["port_modes"]).iter().any(|value| value == "rectangular_te10");
        Self {lines,has_named_mode,has_te10,mode_table:None,pending:None}
    }

    pub(super) fn options(&self, cx: &App) -> Result<Value>
    {
        if self.pending.is_some()
        {
            return Err(Error::Conflict("분산표 원문 선택을 마친 뒤 검토하십시오."));
        }
        let mut rows = Vec::new();
        for (index,line) in self.lines.iter().enumerate()
        {
            let value = line.value(cx)?;
            if !value.trim().is_empty()
            {
                rows.push(format!("{} | {value}",index+1));
            }
        }
        let mut options = json!({"operation":"shift_plane","line_table":rows.join("\n")});
        if let Some(table) = &self.mode_table
        {
            options["mode_table"] = json!(table.rows);
        }
        Ok(options)
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(status("network-transform-line-format","거리(mm) | 위상 속도(m·s⁻¹) | 감쇠(dB·m⁻¹) | 새 기준면".to_owned()))
            .child(status("network-transform-line-coordinate-format",
                "거리 열에 현재 X,Y,Z > 새 X,Y,Z > 바깥 방향 X,Y,Z를 입력할 수 있습니다.".to_owned()))
            .when(self.has_te10, |panel| panel.child(status("network-transform-line-te10-format",
                "TE10은 속도 열에 TE10(내폭mm,내높이mm,상대유전율), 감쇠 열에 0을 입력합니다.".to_owned())))
            .children(self.lines.iter().map(Input::render))
            .when(self.has_named_mode, |panel| panel
                .child(status("network-transform-line-modal-format",
                    "사용자 모드는 속도 열에 MODE(이름), 감쇠 열에 -를 쓰고 UTF-8 분산표를 선택합니다.".to_owned()))
                .child(status("network-transform-modal-columns",
                    "분산표에 포트 | 파 정의 | 시간 부호(+ 또는 -) | 출처를 쓴 뒤 포트 | 주파수(Hz) | 감쇠(Np·m⁻¹) | 위상 상수(rad·m⁻¹) | Z0(Ω) 표본을 입력합니다.".to_owned()))
                .child(div().flex().flex_wrap().gap_2()
                    .child(control("network-transform-modal-select","분산표 선택",84).on_click(cx.listener(choose)))
                    .when_some(self.mode_table.as_ref(), |row,table| row
                        .child(status("network-transform-modal-filename",table.name.clone()))
                        .child(control("network-transform-modal-clear","분산표 선택 해제",85)
                            .on_click(action(cx, |view,_| {
                                if let Some(draft) = view.transform.draft.as_mut()
                                {
                                    draft.plane.mode_table = None;
                                    draft.plane.pending = None;
                                    draft.reviewed = None;
                                }
                            })))))
                .when(self.pending.is_some(), |panel| panel.child(status("network-transform-modal-pending","분산표 원문 선택 중".to_owned()))))
    }
}

fn choose(workspace: &mut Workspace, _: &ClickEvent, _: &mut Window, cx: &mut Context<Workspace>)
{
    let request = workspace.update_results(|view,_| {
        let draft = view.transform.draft.as_mut()?;
        if draft.plane.pending.is_some()
        {
            return None;
        }
        let request = Uuid::new_v4();
        draft.plane.pending = Some(request);
        Some(request)
    }).flatten();
    let Some(request) = request else
    {
        return;
    };
    cx.notify();
    let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,
        prompt:Some("포트별 UTF-8 분산표 선택".into())});
    cx.spawn(async move |entity,cx| {
        let selected = match chooser.await
        {
            Ok(Ok(Some(paths))) if paths.len() == 1 =>
            {
                let path = paths.into_iter().next().expect("선택한 분산표가 필요합니다.");
                cx.background_executor().spawn(async move {open_table(path).map(Some)}).await
            }
            Ok(Ok(Some(_))) => Err(Error::Schema("분산표 파일 하나를 선택하십시오.")),
            Ok(Ok(None)) | Err(_) => Ok(None),
            Ok(Err(_)) => Err(Error::Schema("분산표 파일 선택을 열 수 없습니다.")),
        };
        let _ = entity.update(cx, |workspace,cx| {
            workspace.update_results(|view,_| {
                if let Some(draft) = view.transform.draft.as_mut().filter(|draft| draft.plane.pending == Some(request))
                {
                    draft.plane.pending = None;
                    match selected
                    {
                        Ok(Some(table)) =>
                        {
                            draft.plane.mode_table = Some(table);
                            draft.reviewed = None;
                            view.transform.notice = None;
                        }
                        Ok(None) => {}
                        Err(error) => view.transform.notice = Some((error.to_string(),true)),
                    }
                }
            });
            cx.notify();
        });
    }).detach();
}

fn open_table(path: PathBuf) -> Result<Table>
{
    let name = path.file_name().and_then(|name| name.to_str())
        .ok_or(Error::Schema("분산표 원문의 파일 이름이 필요합니다."))?.to_owned();
    let file = File::open(path)?;
    if !file.metadata()?.is_file()
    {
        return Err(Error::Schema("분산표 파일 하나를 선택하십시오."));
    }
    let mut bytes = Vec::new();
    file.take(MAX_TABLE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_TABLE
    {
        return Err(Error::Resource("분산표는 최대 512 KiB의 텍스트여야 합니다."));
    }
    let rows = String::from_utf8(bytes).map_err(|_| Error::Schema("분산표는 UTF-8 텍스트여야 합니다."))?;
    Ok(Table {name,rows:rows.trim_start_matches('\u{feff}').to_owned()})
}
