//! @brief 검토한 출력을 접수하고 원래 작업의 완료·취소·재시작을 표시한다.

use super::*;
use crate::workspace::named_control;
use std::path::Path;
use std::time::Duration;
use tracewave_core::{DesktopOutputRequest, native_cad_worker};

pub(super) struct OutputWork
{
    pending: Option<Value>,
    watching: bool,
    completed: FocusTarget,
    dismiss: FocusTarget,
}

impl OutputWork
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            pending: None,
            watching: false,
            completed: FocusTarget::new(188, window, cx),
            dismiss: FocusTarget::new(189, window, cx),
        }
    }

    /// @brief 게시 또는 재검수 영수증을 닫기 전에는 새 작업을 받지 않는다.
    pub(super) fn has_pending(&self) -> bool
    {
        self.pending.is_some()
    }

    pub(super) fn has_worker(&self) -> bool
    {
        native_cad_worker().as_deref().is_some_and(Path::is_file)
    }

    pub(super) fn refresh(&mut self, project: &Project) -> Result<()>
    {
        self.pending = project.desktop_output()?;
        Ok(())
    }

    pub(super) fn format(&self) -> Option<&'static str>
    {
        match self.pending.as_ref()?["format"].as_str()?
        {
            "svg" => Some("svg"),
            "dxf" => Some("dxf"),
            "pdf" => Some("pdf"),
            "step" => Some("step"),
            "kicad_pcb" => Some("kicad_pcb"),
            "kicad_mod" => Some("kicad_mod"),
            "gerber_job" => Some("gerber_job"),
            _ => None,
        }
    }

    fn waiting_for_worker(&self, pending: &Value) -> bool
    {
        pending["state"] == "queued" && pending["format"] == "step" && !self.has_worker()
    }
}

impl OutputView
{
    pub(super) fn publish_button(&self, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        if self.work.pending.is_some() || !self.has_review(cx) || self.pin_pending(cx)
        {
            return None;
        }
        let title = match self.mode
        {
            Mode::Drawing if self.preview["can_build"] == true && self.format == "dxf" => "검토한 DXF 게시",
            Mode::Drawing if self.preview["can_build"] == true && self.format == "pdf" => "검토한 PDF 게시",
            Mode::Drawing if self.preview["can_build"] == true => "검토한 SVG 게시",
            Mode::Step if self.work.has_worker() && self.preview["status"] == "preview_only" => "검토한 STEP 게시",
            Mode::Pcb if self.preview["can_build"] == true => match self.preview["format"].as_str()
            {
                Some("kicad_pcb") => "검토한 KiCad 보드 게시",
                Some("kicad_mod") => "검토한 KiCad 풋프린트 게시",
                Some("gerber_job") => "검토한 CAM 전층 게시",
                _ => return None,
            },
            _ => return None,
        };
        let visit = self.visit.id();
        let button = named_control(format!("output-publish-{visit}"), title, 186)
            .accessibility_id("output-publish");
        Some(button.on_click(cx.listener(move |workspace, _, window, cx|
        {
            if workspace.visible_output().is_some_and(|view| view.accepts_publication(visit, window, cx))
            {
                workspace.edit_output(|view, project|
                {
                    view.error = view.publish(project, cx).err().map(|error| error.to_string());
                });
                Self::watch(workspace, cx);
                cx.notify();
            }
        })))
    }

    /// @brief 클릭 직후 확정된 같은 검토를 코어에 한 번 전달한다.
    fn publish(&mut self, project: &mut Project, cx: &App) -> Result<()>
    {
        self.require_pin_decision(cx)?;
        if !self.has_review(cx)
        {
            return Err(Error::Conflict("출력 조건이 변경되었습니다. 현재 원본과 옵션으로 다시 검토하십시오."));
        }
        let request = match self.mode
        {
            Mode::Drawing => DesktopOutputRequest::Drawing {review:&self.preview},
            Mode::Step => DesktopOutputRequest::Step {review:&self.preview},
            Mode::Pcb => DesktopOutputRequest::Pcb {review:&self.preview},
            Mode::Handoff => return Err(Error::Unsupported("보고서 및 인계의 발행 버튼을 사용하십시오.")),
        };
        let response = project.begin_desktop_output(request,native_cad_worker().as_deref())?;
        self.work.pending = Some(response);
        Ok(())
    }

    /// @brief 이미 접수한 작업과 실행할 작업자가 없는 STEP 기록은 새 검수를 시작하지 않는다.
    pub(super) fn can_verify_record(&self) -> bool
    {
        !self.work.has_pending() && self.detail["can_verify"] == true
            && (self.detail["format"] != "step" || self.work.has_worker())
    }

    /// @brief 단추를 만든 발행과 명세를 확인하고 현재 보이는 상세에서만 재검수를 접수한다.
    pub(super) fn verify_button(&self, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        if !self.can_verify_record()
        {
            return None;
        }
        let visit = self.visit.id();
        let job = id(&self.detail)?;
        let manifest = self.detail["manifest_sha256"].as_str().filter(|hash| !hash.is_empty())?.to_owned();
        let title = format!("이 출력 별도 재검수 · {}", &job.to_string()[..8]);
        let button = named_control(format!("output-verify-{visit}"), title, 186)
            .accessibility_id("output-verify");
        Some(button.on_click(cx.listener(move |workspace, _, window, cx|
        {
            if !workspace.visible_output().is_some_and(|view| view.accepts_record(visit, window, cx)
                && view.can_verify_record())
            {
                return;
            }
            workspace.edit_output(|view, project|
            {
                let request = DesktopOutputRequest::Verify {job, manifest: &manifest};
                match project.begin_desktop_output(request, native_cad_worker().as_deref())
                {
                    Ok(pending) =>
                    {
                        view.work.pending = Some(pending);
                        view.error = None;
                    }
                    Err(error) =>
                    {
                        view.error = Some(error.to_string());
                    }
                }
            });
            Self::watch(workspace, cx);
            cx.notify();
        })))
    }

    pub(super) fn work_status(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let pending = self.work.pending.as_ref()?;
        let job = id(pending)?;
        let active = pending["active"] == true;
        let name = if pending["operation_method"] == "export.verify" {"별도 재검수"} else {"출력 게시"};
        let format = pending["format"].as_str().unwrap_or("");
        let format = pcb::format_title(format).map_or_else(|| format.to_ascii_uppercase(),str::to_owned);
        let phase = state(&pending["state"]);
        let mut row = panel().child(label("output-work-status",format!("{format} {name} · {phase}")));
        if let Some(error) = pending["error"]["message_ko"].as_str()
        {
            row = row.child(alert("output-work-error",error.to_owned()));
        }
        if active
        {
            if self.work.waiting_for_worker(pending)
            {
                row = row.child(label("output-work-waiting","이전에 접수했습니다. OCCT 작업자를 연결한 뒤 이 프로젝트를 다시 여십시오.".to_owned()));
            }
            if pending["state"] != "cancel_requested"
            {
                row = row.child(control("output-cancel","현재 출력 작업 취소",187).on_click(work_action(cx,move |view,project,_| {
                    view.work.pending = project.cancel_desktop_output(job)?;
                    view.read_history(project,0)
                })));
            }
        }
        else
        {
            let open = control("output-open-completed","이 작업의 보존 기록",188)
                .on_click(work_action(cx,move |view,project,cx| {
                    let format = view.work.format().ok_or(Error::Integrity("보존한 작업의 출력 형식이 없습니다."))?;
                    if view.format != format
                    {
                        view.require_pin_decision(cx)?;
                    }
                    view.select_work_format(project,format)?;
                    view.detail = project.export_get(job)?;
                    view.details_open = false;
                    Ok(())
                }));
            let dismiss = control("output-dismiss-receipt","접수 상태 닫기",189)
                .on_click(work_action(cx,move |view,project,_| {
                    project.acknowledge_desktop_output(job)?;
                    view.work.pending = None;
                    Ok(())
                }));
            // 그림에서 Tab으로 돌아오면 완료 상태도 함께 읽고, 긴 오류가 있으면 단추를 먼저 보인다.
            let actions = div().flex().flex_wrap().gap_2()
                .child(open.track_focus(&self.work.completed.handle()))
                .child(self.work.dismiss.track(dismiss));
            row = self.work.completed.track_trailing_preview(row.child(actions));
        }
        Some(row)
    }

    /// @brief 프로젝트와 작업 식별자가 일치하는 동안 공용 기록자의 작업 수명을 확인한다.
    pub(crate) fn watch(workspace: &mut Workspace, cx: &mut Context<Workspace>)
    {
        let request = workspace.edit_output(|view,project| {
            let pending = view.work.pending.as_ref()?;
            if view.work.watching || pending["active"] != true || view.work.waiting_for_worker(pending)
            {
                return None;
            }
            let job = id(pending)?;
            view.work.watching = true;
            Some((project.id(),job))
        }).flatten();
        let Some((owner,job)) = request else
        {
            return;
        };
        cx.spawn(async move |entity,cx| {
            loop
            {
                cx.background_executor().timer(Duration::from_millis(125)).await;
                let active = entity.update(cx,|workspace,cx| {
                    let active = workspace.edit_output(|view,project| {
                        if project.id() != owner
                        {
                            return false;
                        }
                        view.progress(project,job)
                    }).unwrap_or(false);
                    cx.notify();
                    active
                }).unwrap_or(false);
                if !active
                {
                    break;
                }
            }
        }).detach();
    }

    fn progress(&mut self, project: &mut Project, job: Uuid) -> bool
    {
        match project.tick_desktop_output(job,native_cad_worker().as_deref())
        {
            Ok(pending) =>
            {
                let active = pending.as_ref().is_some_and(|state| state["job_id"] == json!(job) && state["active"] == true
                    && !self.work.waiting_for_worker(state));
                self.work.pending = pending;
                if active
                {
                    return true;
                }
                if let Err(error) = self.read_history(project,0)
                {
                    self.error = Some(error.to_string());
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        self.work.watching = false;
        false
    }
}

fn work_action(cx: &mut Context<Workspace>, run: impl Fn(&mut OutputView,&mut Project,&App) -> Result<()> + 'static)
    -> impl Fn(&ClickEvent,&mut Window,&mut App) + 'static
{
    cx.listener(move |workspace,_,_,cx| {
        workspace.edit_output(|view,project| {
            view.error = run(view,project,cx).err().map(|error| error.to_string());
        });
        OutputView::watch(workspace,cx);
        cx.notify();
    })
}

fn id(row: &Value) -> Option<Uuid>
{
    row["job_id"].as_str().and_then(|value| Uuid::parse_str(value).ok())
}
