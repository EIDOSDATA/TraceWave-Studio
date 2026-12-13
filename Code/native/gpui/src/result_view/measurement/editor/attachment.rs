//! @brief Windows 파일 선택으로 측정 첨부를 검토하고 초안에 연결한다.

use super::{array, focus, scroll_focus, status};
use crate::workspace::{Workspace, control, section_title};
use gpui::{ClickEvent, Context, Div, FocusHandle, PathPromptOptions, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result, SelectedMeasurementAttachment};
use uuid::Uuid;

const CHOICES: [(&str, &str, &str); 5] = [
    ("calibration","measurement-pick-calibration","교정 원문 선택"),
    ("specimen","measurement-pick-specimen","시료 원문 선택"),
    ("environment","measurement-pick-environment","환경 원문 선택"),
    ("other","measurement-pick-uncertainty","불확도 근거 원문 선택"),
    ("processing","measurement-pick-processing","외부 처리 원문 선택"),
];

struct RawFile
{
    file: SelectedMeasurementAttachment,
    role: &'static str,
    command: Uuid,
}

pub(super) struct Attachments
{
    pending: Option<Uuid>,
    selected: Option<RawFile>,
    known: Vec<Value>,
    inherited: Vec<Value>,
    linked: Vec<Value>,
    show_known: bool,
    pick_focus: [FocusHandle; CHOICES.len()],
    pick_anchor: ScrollAnchor,
    _pick_scroll: [Subscription; CHOICES.len()],
}

impl Attachments
{
    pub(super) fn new(known: &Value, inherited: &Value, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let pick_anchor = ScrollAnchor::for_handle(scroll.clone());
        let pick_focus = CHOICES.map(|_| cx.focus_handle().tab_index(89).tab_stop(true));
        let pick_scroll = std::array::from_fn(|index| scroll_focus(&pick_focus[index],&pick_anchor,window,cx));
        Self {pending:None,selected:None,known:array(known).to_vec(),inherited:array(inherited).to_vec(),linked:Vec::new(),
            show_known:false,pick_focus,pick_anchor,_pick_scroll:pick_scroll}
    }

    pub(super) fn focus_for(&self, role: &str) -> FocusHandle
    {
        let index = CHOICES.iter().position(|(candidate,_,_)| *candidate == role).unwrap_or(0);
        self.pick_focus[index].clone()
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2().child(section_title("측정 첨부 원문"));
        if self.pending.is_some()
        {
            panel = panel.child(status("measurement-attachment-dialog","첨부 원문 선택 중".to_owned()));
        }
        else
        {
            let mut buttons = div().id("measurement-attachment-choices").anchor_scroll(Some(self.pick_anchor.clone()))
                .flex().flex_wrap().gap_2().children(CHOICES.into_iter().zip(&self.pick_focus).map(|((role,id,title),focus)| {
                    pick_control(id,title,role,cx).track_focus(focus)
                }));
            if !self.known.is_empty()
            {
                buttons = buttons.child(control("measurement-link-known","보관한 원문",89).aria_selected(self.show_known)
                    .on_click(cx.listener(flip_known)));
            }
            panel = panel.child(buttons);
        }
        if let Some(selected) = self.selected.as_ref().filter(|_| self.pending.is_none())
        {
            let (name,media,bytes,digest) = selected.file.description();
            panel = panel
                .child(status("measurement-picked-attachment",format!("{name} · {} · {media} · {bytes}바이트",role_label(selected.role))))
                .child(status("measurement-picked-attachment-sha",format!("원문 SHA-256 {digest}")))
                .child(div().flex().flex_wrap().gap_2()
                    .child(control("measurement-register-attachment","검토한 원문 등록 및 연결",89)
                        .on_click(cx.listener(register)))
                    .child(control("measurement-discard-attachment","첨부 선택 취소",89)
                        .on_click(cx.listener(discard))));
        }

        if self.show_known
        {
            let available = self.known.iter().filter(|item| !self.inherited.iter().chain(&self.linked)
                .any(|linked| linked["id"] == item["id"]));
            for (index,item) in available.enumerate()
            {
                let label = format!("{} 연결",description(item));
                let descriptor = item.clone();
                panel = panel.child(attachment_button(format!("measurement-known-{index}"),label)
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.edit_results(|view, _| {
                            if let Some(draft) = &mut view.measurement.editor
                            {
                                draft.attachments.link(descriptor.clone());
                                draft.review = None;
                                view.measurement.notice = None;
                            }
                        });
                        cx.notify();
                    })));
            }
        }
        for (index,item) in self.inherited.iter().enumerate()
        {
            panel = panel.child(status(format!("measurement-inherited-{index}"),format!("이전 기록 · {}",description(item))));
        }
        for (index,item) in self.linked.iter().enumerate()
        {
            let id = item["id"].clone();
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .child(status(format!("measurement-linked-{index}"),format!("연결할 원문 · {}",description(item))))
                .child(attachment_button(format!("measurement-unlink-{index}"),format!("{} 연결 해제",description(item)))
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.edit_results(|view, _| {
                            if let Some(draft) = &mut view.measurement.editor
                            {
                                draft.attachments.linked.retain(|item| item["id"] != id);
                                draft.review = None;
                                view.measurement.notice = None;
                            }
                        });
                        cx.notify();
                    }))));
        }
        panel
    }

    pub(super) fn record_attachments(&self) -> impl Iterator<Item = &Value>
    {
        self.inherited.iter().chain(&self.linked)
    }

    pub(super) fn collect(&self, original: &Value, values: &mut Map<String, Value>) -> Result<()>
    {
        if self.pending.is_some() || self.selected.is_some()
        {
            return Err(Error::Conflict("선택한 원문의 등록을 마치거나 선택을 취소한 뒤 기록을 검토하십시오."));
        }
        if self.linked.is_empty()
        {
            return Ok(());
        }
        let mut attachments = self.inherited.clone();
        for added in &self.linked
        {
            if !attachments.iter().any(|item| item["id"] == added["id"])
            {
                attachments.push(added.clone());
            }
        }
        values.insert("attachments".to_owned(),Value::Array(attachments));

        let leaf = &original["calibration"]["certificate_refs"];
        let mut references = array(&leaf["value"]).to_vec();
        let existing = references.len();
        for item in self.linked.iter().filter(|item| item["role"] == "calibration")
        {
            if !references.contains(&item["artifact"])
            {
                references.push(item["artifact"].clone());
            }
        }
        if existing != references.len()
        {
            let evidence = leaf["evidence"].as_str().filter(|evidence| *evidence != "unknown").unwrap_or("reported");
            values.insert("calibration.certificate_refs".to_owned(),
                json!({"value":references,"evidence":evidence,"source_refs":array(&leaf["source_refs"])}));
        }
        Ok(())
    }

    fn link(&mut self, descriptor: Value)
    {
        if !self.known.iter().any(|item| item["id"] == descriptor["id"])
        {
            self.known.push(descriptor.clone());
        }
        if !self.inherited.iter().chain(&self.linked).any(|item| item["id"] == descriptor["id"])
        {
            self.linked.push(descriptor);
        }
    }
}

fn pick_control(id: &'static str, title: &'static str, role: &'static str, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    super::super::navigation::trigger(control(id,title,89), cx, move |workspace, _, cx| choose(workspace,role,cx))
}

fn attachment_button(id: String, label: String) -> gpui::Stateful<Div>
{
    div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(label.clone())
        .tab_index(89).border_1().rounded(gpui::px(4.)).border_color(gpui::rgb(0x8298aa))
        .px_2().py_1().focus(|button| button.border_color(gpui::rgb(0x125ca5))).child(label)
}

fn description(item: &Value) -> String
{
    format!("{} · {} · {}바이트",item["name"].as_str().unwrap_or("첨부"),
        role_label(item["role"].as_str().unwrap_or_default()),item["artifact"]["bytes"].as_u64().unwrap_or(0))
}

fn role_label(role: &str) -> &'static str
{
    match role
    {
        "calibration" => "교정",
        "specimen" => "시료",
        "environment" => "환경",
        "processing" => "외부 처리",
        _ => "기타",
    }
}

fn flip_known(workspace: &mut Workspace, _: &ClickEvent, _: &mut Window, cx: &mut Context<Workspace>)
{
    workspace.edit_results(|view, _| {
        if let Some(draft) = &mut view.measurement.editor
        {
            draft.attachments.show_known = !draft.attachments.show_known;
        }
    });
    cx.notify();
}

fn discard(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        if draft.attachments.pending.is_some()
        {
            return None;
        }
        let selected = draft.attachments.selected.take()?;
        view.measurement.notice = None;
        Some(draft.attachments.focus_for(selected.role))
    }).flatten();
    focus(next,window,cx);
}

/// @brief 새 원문을 읽는 데 성공할 때만 선택을 교체한다. 취소·오류 시 직전 원문과 역할을 유지한다.
fn choose(workspace: &mut Workspace, role: &'static str, cx: &mut Context<Workspace>)
{
    let request = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        if draft.attachments.pending.is_some()
        {
            return None;
        }
        let request = Uuid::new_v4();
        draft.attachments.pending = Some(request);
        draft.review = None;
        view.measurement.notice = None;
        Some(request)
    }).flatten();
    let Some(request) = request else
    {
        return;
    };
    cx.notify();
    let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,
        prompt:Some(format!("{} 첨부 원문 선택",role_label(role)).into())});
    cx.spawn(async move |entity, cx| {
        let selected = match chooser.await
        {
            Ok(Ok(Some(paths))) =>
            {
                let mut paths = paths.into_iter();
                match paths.next()
                {
                    Some(path) if paths.next().is_none() => cx.background_executor().spawn(async move {
                        SelectedMeasurementAttachment::open(path).map(Some).map_err(|error| error.to_string())
                    }).await,
                    _ => Err("첨부 원문 파일 하나를 선택하십시오.".to_owned()),
                }
            }
            Ok(Ok(None)) | Err(_) => Ok(None),
            Ok(Err(error)) => Err(format!("첨부 파일 선택을 열 수 없습니다. {error}")),
        };
        let _ = entity.update(cx, |workspace, cx| {
            workspace.edit_results(|view, _| {
                if let Some(draft) = view.measurement.editor.as_mut().filter(|draft| draft.attachments.pending == Some(request))
                {
                    draft.attachments.pending = None;
                    match selected
                    {
                        Ok(Some(file)) => draft.attachments.selected = Some(RawFile {file,role,command:request}),
                        Ok(None) => view.measurement.notice = Some(("첨부 선택을 취소했습니다.".to_owned(),false)),
                        Err(error) => view.measurement.notice = Some((error,true)),
                    }
                }
            });
            cx.notify();
        });
    }).detach();
}

fn register(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, project| {
        let view = &mut result.measurement;
        let draft = view.editor.as_mut()?;
        if draft.attachments.pending.is_some()
        {
            return None;
        }
        let selected = draft.attachments.selected.take()?;
        let origin = draft.attachments.focus_for(selected.role);
        match project.register_measurement_attachment_file(&selected.file,selected.role,draft.revision,selected.command)
        {
            Ok(descriptor) =>
            {
                let name = descriptor["name"].as_str().unwrap_or("첨부");
                view.notice = Some((format!("{name} 원문을 등록하고 이 기록에 연결했습니다."),false));
                if let Some(known) = view.page["attachments"].as_array_mut().filter(|items| {
                    !items.iter().any(|item| item["id"] == descriptor["id"])
                })
                {
                    known.push(descriptor.clone());
                    known.sort_unstable_by(|a,b| a["id"].as_str().cmp(&b["id"].as_str()));
                }
                draft.attachments.link(descriptor);
                draft.review = None;
            }
            Err(error) =>
            {
                view.notice = Some((error.to_string(),true));
                if !matches!(error, Error::Conflict(_))
                {
                    draft.attachments.selected = Some(selected);
                }
            }
        }
        Some(origin)
    }).flatten();
    focus(next,window,cx);
}
