//! @brief 현재 선택한 원래 발행을 확인한 뒤 검증 사본만 별도 저장한다.

use super::*;

/// @brief 취소된 발행, 미확인 결과나 별도 재검수 보고서를 복사 대상으로 허용하지 않는다.
pub(super) fn copy_owner(item: &Value) -> Option<Uuid>
{
    if item["operation_method"] != "export.build" || item["state"] != "completed"
        || !evidence::passed(item) || item["manifest_sha256"].as_str().is_none_or(str::is_empty)
        || !matches!(item["format"].as_str(), Some("kicad_pcb" | "kicad_mod" | "gerber_job"))
    {
        return None;
    }
    uuid(&item["job_id"])
}

impl OutputView
{
    /// @brief 이전 저장의 완료 신호와 지금 보이는 새 저장 단추의 수명을 구분한다.
    pub(in crate::output_view) fn can_copy_record(&self) -> bool
    {
        self.mode == Mode::Pcb && self.pcb.saving.is_none() && copy_owner(&self.detail).is_some()
    }

    /// @brief 저장 중이거나 이미 완료한 메시지는 같은 출력의 상세에만 표시한다.
    pub(in crate::output_view) fn pcb_copy_control(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        if self.mode != Mode::Pcb
        {
            return None;
        }
        let id = copy_owner(&self.detail)?;
        let mut area = div().flex().flex_col().gap_2();
        if self.pcb.saving.is_none()
        {
            let visit = self.visit.id();
            let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
            {
                if workspace.visible_output().is_some_and(|view| view.accepts_record(visit, window, cx))
                {
                    begin_pcb_copy(workspace, id, cx);
                }
            }));
            let click = activate.clone();
            let title = format!("검증 사본 ZIP 저장 · {}", &id.to_string()[..8]);
            area = area.child(crate::workspace::named_control(format!("pcb-save-copy-{visit}"), title, 190)
                .accessibility_id("pcb-save-copy")
                .on_click(move |_, window, cx| click(&(), window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx)));
        }
        else if self.pcb.saving.is_some_and(|(_, owner)| owner == id)
        {
            area = area.child(label("pcb-save-copy-progress", "제조 검증 사본을 저장하는 중입니다.".to_owned()));
        }
        if let Some((_, text, error)) = self.pcb.copy_status.as_ref().filter(|(owner, _, _)| *owner == id)
        {
            if *error
            {
                area = area.child(alert("pcb-save-copy-error", text.clone()));
            }
            else
            {
                area = area.child(div().id("pcb-save-copy-status").accessibility_id("pcb-save-copy-status")
                    .role(Role::Status).aria_label(text.clone()).text_sm().child(text.clone()));
            }
        }
        Some(area)
    }
}

/// @brief 별도 저장 경로를 묻기 직전에 같은 원본과 매니페스트를 코어에서 다시 읽는다.
fn begin_pcb_copy(workspace: &mut Workspace, owner: Uuid, cx: &mut Context<Workspace>)
{
    let pending = workspace.edit_output(|view, project|
    {
        if view.mode != Mode::Pcb || view.pcb.saving.is_some() || copy_owner(&view.detail) != Some(owner)
        {
            return None;
        }
        let digest = view.detail["manifest_sha256"].as_str()?;
        match project.desktop_pcb_copy(owner, digest)
        {
            Ok(copy) =>
            {
                let token = Uuid::new_v4();
                view.pcb.saving = Some((token, owner));
                view.pcb.copy_status = None;
                Some((token, copy))
            }
            Err(error) =>
            {
                view.pcb.copy_status = Some((owner, error.to_string(), true));
                None
            }
        }
    }).flatten();
    let Some((token, copy)) = pending else
    {
        cx.notify();
        return;
    };
    let receiver = cx.prompt_for_new_path(std::path::Path::new(""), Some(copy.file_name()));
    cx.spawn(async move |entity, cx|
    {
        let (message, failed) = match receiver.await
        {
            Ok(Ok(Some(path))) => cx.background_executor().spawn(async move
            {
                match copy.save_to(&path)
                {
                    Ok(()) => (format!("제조 검증 사본을 저장했습니다. {}", path.display()), false),
                    Err(error) => (error.to_string(), true),
                }
            }).await,
            Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"), true),
            _ => ("제조 검증 사본 저장을 취소했습니다.".to_owned(), false),
        };
        let _ = entity.update(cx, |workspace, cx|
        {
            workspace.edit_output(|view, _|
            {
                if view.pcb.saving == Some((token, owner))
                {
                    view.pcb.saving = None;
                    view.pcb.copy_status = Some((owner, message, failed));
                }
            });
            cx.notify();
        });
    }).detach();
    cx.notify();
}
