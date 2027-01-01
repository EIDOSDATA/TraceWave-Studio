//! @brief 한글 조합과 뒤늦은 응답을 구별하고 동일 조회를 한 번만 진행한다.

use super::*;

impl Input
{
    /// @brief ID와 발급 구간만 UUID로 해석한다. 사용자가 입력한 요청 키에는 공백을 포함할 수 있다.
    fn lookup(&self, source: &DesktopRequestSource) -> Result<Value, String>
    {
        match self
        {
            Self::Identity(text) =>
            {
                let id = text.trim().parse().map_err(|_| "명령·작업·발행·첨부·연구·PCB 전송·RF 캠페인의 UUID를 입력하십시오.".to_owned())?;
                source.lookup_request_id(id)
            }
            Self::Key(epoch, key) =>
            {
                let epoch = epoch.trim().parse().map_err(|_| "요청 키 발급 구간의 UUID를 입력하십시오.".to_owned())?;
                source.lookup_request_key(epoch, key)
            }
        }.map_err(lookup_error)
    }
}

/// @brief 읽기 전용 조회가 실패하면 재전송 대신 어떤 사본을 확인할지 안내한다.
fn lookup_error(error: tracewave_core::Error) -> String
{
    let message = crate::core_display::error(&error);
    match error
    {
        tracewave_core::Error::MissingArtifact(_) =>
        {
            format!("{message} 원문이 포함된 프로젝트 사본에서 다시 확인하세요.")
        }
        tracewave_core::Error::Integrity(_) =>
        {
            format!("{message} 요청을 다시 보내지 말고 보존 사본과 대조하세요.")
        }
        _ => message,
    }
}

/// @brief 불일치가 확인되면 원본 대조를 안내하며 같은 요청의 재전송을 권하지 않는다.
#[test]
fn damaged_receipt_directs_the_user_to_the_preserved_copy()
{
    let message = lookup_error(tracewave_core::Error::Integrity("첨부 파일이 다릅니다."));
    assert!(message.contains("요청을 다시 보내지 말고 보존 사본과 대조"));
}

impl Studio
{
    /// @brief 선택한 프로젝트에서 원래 요청을 찾는 입력 화면을 연다.
    pub(in crate::recovery) fn open_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = self.recovery.as_ref().filter(|view| !view.loading && !view.publishing) else
        {
            return;
        };
        if let Some((path, preview)) = &recovery.session.report
        {
            let project = ReceiptProject
            {
                source: preview.desktop_request_source(path),
                name: preview.saved.name.clone().into(),
                saved: preview.saved.id,
            };
            self.open_request_lookup(project, recovery.authority_focus.clone(), window, cx);
        }
    }

    /// @brief 조회 중에는 기존 편집기와 작업 감시를 유지하고 입력기만 별도로 만든다.
    pub(crate) fn open_request_lookup(&mut self, project: ReceiptProject, return_focus: FocusHandle,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let query = cx.new(|cx| Note::new("edit-authority-command", "명령·작업·발행·첨부·연구·PCB 전송·RF 캠페인 ID", cx).with_tab_index(7));
        let epoch = cx.new(|cx| Note::new("edit-authority-epoch", "요청 키 발급 구간 UUID", cx).with_tab_index(7));
        let key = cx.new(|cx| Note::new("edit-authority-key", "보낸 요청 키", cx).with_tab_index(8));
        let observers = [&query, &epoch, &key].into_iter().map(|note|
        {
            let mut previous = Some(String::new());
            cx.observe(note, move |studio, changed, cx|
            {
                if let Some(view) = &mut studio.authority
                    && view.controls.observe_input(&mut previous, changed.read(cx).committed_value())
                {
                    if view.submitted.is_some() && view.submitted != view.input(cx)
                    {
                        view.invalidate();
                    }
                    cx.notify();
                }
            })
        }).collect();
        query.read(cx).focus.clone().focus(window, cx);
        self.authority = Some(EditAuthority
        {
            controls: controls::Controls::new(), project, return_focus,
            key_hidden: false,
            scroll: gpui::ScrollHandle::new(),
            query, epoch, key, by_key: false, _observers: observers, pending: None, submitted: None, result: None,
            read: cx.focus_handle().tab_index(9).tab_stop(true),
            status: cx.focus_handle().tab_index(10).tab_stop(true),
        });
        cx.notify();
    }

    /// @brief 조회 방법을 바꿔도 앞서 입력한 명령과 요청 키를 보존한다.
    pub(super) fn switch_authority_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.authority
            && view.input(cx).is_some()
        {
            view.invalidate();
            view.controls = controls::Controls::new();
            view.by_key = !view.by_key;
            if view.by_key && view.key_hidden
            {
                view.read.focus(window, cx);
            }
            else
            {
                let target = if view.by_key { &view.epoch } else { &view.query };
                target.read(cx).focus.clone().focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 결과를 공유할 때 키와 발급 구간을 화면과 접근성 트리에서 함께 가린다.
    pub(super) fn toggle_request_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.authority && view.by_key && view.input(cx).is_some()
        {
            view.controls = controls::Controls::new();
            view.key_hidden = !view.key_hidden;
            let focus = if !view.key_hidden
            {
                view.epoch.read(cx).focus.clone()
            }
            else if view.result.is_some()
            {
                view.status.clone()
            }
            else
            {
                view.read.clone()
            };
            focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 늦은 응답을 버리고 명령 찾기를 불렀던 위치나 복구 단추로 돌아간다.
    pub(crate) fn close_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.authority.take()
        {
            view.return_focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 현재 입력과 조회 토큰이 일치할 때만 결과를 표시한다.
    pub(super) fn lookup_edit_authority(&mut self, _: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.authority else
        {
            return;
        };
        let Some(input) = view.input(cx).filter(|_| view.pending.is_none()) else
        {
            return;
        };
        let source = view.project.source.clone();
        let token = Uuid::new_v4();
        view.controls.renew_read();
        view.pending = Some(token);
        view.scroll.set_offset(Default::default());
        view.submitted = Some(input.clone());
        view.result = None;
        cx.spawn(async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move { input.lookup(&source) }).await;
            let _ = entity.update(cx, |studio, cx|
            {
                if let Some(view) = studio.authority.as_mut()
                    .filter(|view| view.pending == Some(token))
                {
                    view.controls.renew_read();
                    view.pending = None;
                    if view.submitted == view.input(cx)
                    {
                        view.result = Some(result);
                    }
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }
}
