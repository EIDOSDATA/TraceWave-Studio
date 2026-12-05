//! @brief PCB 원문 읽기와 적용을 현재 프로젝트의 모달 작업 보기로 연결한다.

use super::*;
use crate::note::Note;
use gpui::{App, Div, Entity, FocusHandle, PathPromptOptions, Stateful};
use std::collections::{BTreeMap,BTreeSet};
use std::time::Duration;
use tracewave_core::{Error,SelectedPcbSources};

mod view;

#[derive(Clone,Copy,Eq,PartialEq)]
enum Tab
{
    Files,
    Mapping,
    Review,
    Source,
}

struct Review
{
    input: Value,
    result: Value,
    command: Uuid,
}

pub(super) struct ImportView
{
    tab: Tab,
    context: Value,
    details: Value,
    format: Option<String>,
    show_vendors: bool,
    upload: Option<Uuid>,
    choosing: Option<Uuid>,
    watching: Option<Uuid>,
    layers: BTreeMap<String,String>,
    nets: BTreeMap<String,Option<String>>,
    flags: BTreeSet<&'static str>,
    losses: BTreeSet<String>,
    bottom: bool,
    position: [Entity<Note>;3],
    reason: Entity<Note>,
    show_before: bool,
    review: Option<Review>,
    receipt: Value,
    error: Option<String>,
    scroll: ScrollHandle,
    title_focus: FocusHandle,
}

impl ImportView
{
    fn open(project: &Project, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let context = project.pcb_import_context()?;
        let position = [("pcb-import-x","배치 X mm"),("pcb-import-y","배치 Y mm"),("pcb-import-angle","배치 회전 °")]
            .map(|(id,label)| cx.new(|cx| Note::new(id,label,cx).with_tab_index(68)));
        let reason = cx.new(|cx| Note::new("pcb-import-reason","원문 적용 이유",cx).with_tab_index(74));
        for field in position.iter().chain([&reason])
        {
            cx.observe(field, |workspace,_,cx| {
                if let Some(import) = &mut workspace.pcb_import
                {
                    import.review = None;
                    cx.notify();
                }
            }).detach();
        }
        let title_focus = cx.focus_handle();
        title_focus.focus(window,cx);
        Ok(Self {tab:Tab::Files,context,details:Value::Null,format:None,show_vendors:false,upload:None,choosing:None,
            watching:None,layers:BTreeMap::new(),nets:BTreeMap::new(),flags:BTreeSet::new(),losses:BTreeSet::new(),bottom:false,
            position,reason,show_before:false,review:None,receipt:Value::Null,error:None,scroll:ScrollHandle::new(),title_focus})
    }

    fn refresh(&mut self, project: &Project) -> Result<()>
    {
        self.context = project.pcb_import_context()?;
        if let Some(upload) = self.upload
        {
            self.details = project.pcb_import_get(upload)?;
        }
        Ok(())
    }

    fn select(&mut self, project: &Project, upload: Uuid) -> Result<()>
    {
        self.details = project.pcb_import_get(upload)?;
        self.upload = Some(upload);
        self.review = None;
        self.layers.clear();
        self.nets.clear();
        self.flags.clear();
        self.losses.clear();
        self.bottom = false;
        self.receipt = Value::Null;
        Ok(())
    }

    fn tab(&mut self, tab: Tab)
    {
        self.tab = tab;
        self.scroll.set_offset(Default::default());
    }

    fn ready(&self) -> bool
    {
        self.details["parse_state"] == "completed" && self.details["applied_revision"].is_null()
    }

    fn parsing(&self) -> bool
    {
        matches!(self.details["parse_state"].as_str(),Some("queued" | "running" | "cancel_requested"))
    }

    fn selected_sources<'a>(&'a self, key: &str) -> impl Iterator<Item=&'a Value>
    {
        items(&self.details["mapping_sources"][key]).filter(|row| {
            let contacts = row["contacts_only"] == true;
            let regions = row["regions_only"] == true;
            !contacts && !regions || contacts && self.flags.contains("include_contacts") || regions && self.flags.contains("include_regions")
        })
    }

    fn profile_only(&self) -> bool
    {
        self.details["mapping_sources"]["manufacturing_profile_available"] == true && self.flags.contains("outline_only")
    }

    fn placement_needed(&self) -> bool
    {
        self.details["format"].as_str().is_some_and(|value| value == "kicad_mod" || value.starts_with("vendor_"))
    }

    fn input(&self, project: &Project, cx: &App) -> Result<Value>
    {
        if !self.ready()
        {
            return Err(Error::Conflict("읽기를 마친 미적용 원문을 먼저 선택하십시오."));
        }
        let reason = self.reason.read(cx).committed_value().filter(|value| !value.trim().is_empty())
            .ok_or(Error::Schema("원문 적용 이유를 입력한 뒤 확정하십시오."))?;
        let context = project.pcb_import_context()?;
        let mut mapping = json!({"board_id":context["board_id"],"frame_id":context["frame_id"],"layers":[],"nets":[],"placement":null});
        if !self.profile_only()
        {
            let mut layers = Vec::new();
            let mut nets = Vec::new();
            for row in self.selected_sources("layers")
            {
                let source = string(&row["source"]);
                let target = self.layers.get(source).ok_or(Error::Conflict("모든 원문 층의 현재 대상을 선택하십시오."))?;
                layers.push(json!({"source":source,"target":target}));
            }
            for row in self.selected_sources("nets")
            {
                let source = string(&row["source"]);
                let target = self.nets.get(source).ok_or(Error::Conflict("미연결을 포함하여 모든 원문 넷을 대응하십시오."))?;
                nets.push(json!({"source":source,"target":target}));
            }
            mapping["layers"] = json!(layers);
            mapping["nets"] = json!(nets);
        }
        if self.details["mapping_sources"]["manufacturing_profile_available"] == true
        {
            for flag in ["include_contacts","include_regions","include_components","adopt_stack"]
            {
                mapping[flag] = json!(self.flags.contains(flag));
            }
        }
        if self.placement_needed()
        {
            let quantity = |index: usize, unit| -> Result<Value> {
                let value = self.position[index].read(cx).committed_value().map(str::trim)
                    .filter(|text| text.parse::<f64>().is_ok_and(f64::is_finite))
                    .ok_or(Error::Schema("배치 원점과 회전을 유한 숫자로 입력하십시오."))?;
                Ok(json!({"text":value,"unit":unit,"source_refs":[reason]}))
            };
            let side = if self.details["format"] != "kicad_mod"
            {
                Value::Null
            }
            else if self.bottom
            {
                json!("bottom")
            }
            else
            {
                json!("top")
            };
            mapping["placement"] = json!({"origin":[quantity(0,"mm")?,quantity(1,"mm")?],"rotation":quantity(2,"deg")?,"side":side});
        }
        Ok(json!({"upload_id":self.upload,"expected_revision":project.head(),"reason":reason,"mapping":mapping,
            "acknowledged_losses":self.losses}))
    }
}

impl Workspace
{
    /// @brief 본창의 메모와 탐색 동작을 원문 모달이 닫힐 때까지 숨긴다.
    pub(crate) fn pcb_import_is_open(&self) -> bool
    {
        self.pcb_import.is_some()
    }

    pub(super) fn open_pcb_import(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match ImportView::open(&self.project,window,cx)
        {
            Ok(import) => self.pcb_import = Some(import),
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn choose_pcb_files(&mut self, cx: &mut Context<Self>)
    {
        let Some(import) = &mut self.pcb_import else {return;};
        let Some(format) = import.format.clone().filter(|_| import.choosing.is_none() && !import.parsing()) else {return;};
        let project = self.project.id();
        let revision = self.project.head();
        let request = Uuid::new_v4();
        import.choosing = Some(request);
        import.error = None;
        let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:format == "gerber_job",
            prompt:Some("PCB 및 CAM 원문 선택".into())});
        cx.spawn(async move |entity,cx| {
            let chosen = match chooser.await
            {
                Ok(Ok(Some(paths))) => cx.background_executor().spawn(async move {
                    SelectedPcbSources::open(&format,&paths).map(Some).map_err(|error| error.to_string())
                }).await,
                Ok(Ok(None)) | Err(_) => Ok(None),
                Ok(Err(error)) => Err(error.to_string()),
            };
            let _ = entity.update(cx,|workspace,cx| {
                let Some(import) = &mut workspace.pcb_import else {return;};
                if import.choosing != Some(request) || workspace.project.id() != project
                {
                    return;
                }
                import.choosing = None;
                match chosen
                {
                    Ok(Some(files)) =>
                    {
                        let registration = workspace.project.begin_desktop_pcb_import(revision,files).and_then(|ack| {
                            import.select(&workspace.project,uuid(&ack["upload_id"])?)?;
                            import.refresh(&workspace.project)
                        });
                        import.error = registration.err().map(|error| error.to_string());
                    }
                    Ok(None) => (),
                    Err(error) => import.error = Some(error),
                }
                workspace.watch_pcb_import(cx);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn watch_pcb_import(&mut self, cx: &mut Context<Self>)
    {
        let Some(import) = &mut self.pcb_import else {return;};
        let Some(upload) = import.upload.filter(|id| import.parsing() && import.watching != Some(*id)) else {return;};
        import.watching = Some(upload);
        let owner = self.project.id();
        cx.spawn(async move |entity,cx| {
            cx.background_executor().timer(Duration::from_millis(125)).await;
            let _ = entity.update(cx,|workspace,cx| {
                if workspace.project.id() != owner
                {
                    return;
                }
                let result = workspace.project.tick_desktop_pcb_import(upload);
                if let Some(import) = &mut workspace.pcb_import
                {
                    if import.watching == Some(upload)
                    {
                        import.watching = None;
                    }
                    if import.upload == Some(upload)
                    {
                        match result
                        {
                            Ok(value) => import.details = value,
                            Err(error) => import.error = Some(error.to_string()),
                        }
                    }
                    let _ = import.refresh(&workspace.project);
                }
                cx.notify();
            });
        }).detach();
    }

    fn review_pcb_import(&mut self, cx: &mut Context<Self>) -> Result<()>
    {
        let import = self.pcb_import.as_mut().ok_or(Error::Conflict("열린 PCB 원문 검토가 필요합니다."))?;
        import.review = None;
        let input = import.input(&self.project,cx)?;
        let result = self.project.pcb_import_preview(&input)?;
        import.review = Some(Review {input,result,command:Uuid::new_v4()});
        Ok(())
    }

    fn apply_pcb_import(&mut self, cx: &mut Context<Self>) -> Result<()>
    {
        let import = self.pcb_import.as_mut().ok_or(Error::Conflict("열린 PCB 원문 검토가 필요합니다."))?;
        let review = import.review.as_ref().filter(|review| review.result["can_apply"] == true)
            .ok_or(Error::Conflict("설계에 적용할 후보를 먼저 검토하십시오."))?;
        if import.input(&self.project,cx)? != review.input
        {
            import.review = None;
            return Err(Error::Conflict("대응 또는 원본 개정이 바뀌었습니다. 후보를 다시 검토하십시오."));
        }
        import.receipt = self.project.apply_desktop_pcb_import(&review.input,string(&review.result["review_hash"]),review.command)?;
        import.review = None;
        import.refresh(&self.project)?;
        Ok(())
    }
}

fn items(value: &Value) -> impl Iterator<Item=&Value>
{
    value.as_array().into_iter().flatten()
}

fn string(value: &Value) -> &str
{
    value.as_str().unwrap_or_default()
}

fn uuid(value: &Value) -> Result<Uuid>
{
    Uuid::parse_str(string(value)).map_err(|_| Error::Integrity("권위 PCB 기록의 식별자가 필요합니다."))
}
