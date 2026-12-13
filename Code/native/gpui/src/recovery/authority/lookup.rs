//! @brief 한글 조합과 뒤늦은 응답을 구별하고 동일 조회를 한 번만 진행한다.

use super::*;
use tracewave_core::DesktopRecoveryPreview;

impl Input
{
    /// @brief ID와 발급 구간만 UUID로 해석한다. 사용자가 입력한 요청 키에는 공백을 포함할 수 있다.
    fn lookup(&self, project: &DesktopRecoveryPreview, path: &Path) -> Result<Value, String>
    {
        match self
        {
            Self::Identity(text) =>
            {
                let id = text.trim().parse().map_err(|_| "명령·작업·발행 UUID를 입력하십시오.".to_owned())?;
                project.lookup_request_id(path, id)
            }
            Self::Key(epoch, key) =>
            {
                let epoch = epoch.trim().parse().map_err(|_| "요청 키 발급 구간의 UUID를 입력하십시오.".to_owned())?;
                project.lookup_request_key(path, epoch, key)
            }
        }.map_err(|error| error.to_string())
    }
}

impl Studio
{
    /// @brief 선택한 프로젝트에서 원래 요청을 찾는 입력 화면을 연다.
    pub(in crate::recovery) fn open_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = self.recovery.as_mut().filter(|view| view.report.is_some() && !view.loading) else
        {
            return;
        };
        let query = cx.new(|cx| Note::new("edit-authority-command", "명령·작업·발행 ID", cx).with_tab_index(7));
        let epoch = cx.new(|cx| Note::new("edit-authority-epoch", "요청 키 발급 구간 UUID", cx).with_tab_index(7));
        let key = cx.new(|cx| Note::new("edit-authority-key", "보낸 요청 키", cx).with_tab_index(8));
        let observers = [&query, &epoch, &key].into_iter().map(|note| cx.observe(note, |studio, _, cx|
        {
            if let Some(view) = studio.recovery.as_mut().and_then(|r| r.authority.as_mut())
                && view.submitted.is_some() && view.submitted != view.input(cx)
            {
                view.invalidate();
                cx.notify();
            }
        })).collect();
        query.read(cx).focus.clone().focus(window, cx);
        recovery.authority = Some(EditAuthority
        {
            query, epoch, key, by_key: false, _observers: observers, pending: None, submitted: None, result: None,
            read: cx.focus_handle().tab_index(9).tab_stop(true),
            status: cx.focus_handle().tab_index(10).tab_stop(true),
        });
        cx.notify();
    }

    /// @brief 조회 방법을 바꿔도 앞서 입력한 명령과 요청 키를 보존한다.
    pub(super) fn switch_authority_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.recovery.as_mut().and_then(|r| r.authority.as_mut())
            && view.input(cx).is_some()
        {
            view.invalidate();
            view.by_key = !view.by_key;
            let target = if view.by_key { &view.epoch } else { &view.query };
            target.read(cx).focus.clone().focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 조회를 닫으면 늦은 응답은 버리고 처음 들어온 복구 단추로 돌아간다.
    pub(super) fn close_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(recovery) = &mut self.recovery
        {
            recovery.authority = None;
            recovery.authority_focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 현재 입력과 조회 토큰이 일치할 때만 결과를 표시한다.
    pub(super) fn lookup_edit_authority(&mut self, _: &mut Window, cx: &mut Context<Self>)
    {
        let Some(recovery) = &mut self.recovery else
        {
            return;
        };
        let (Some((path, preview)), Some(view)) = (&recovery.report, &mut recovery.authority) else
        {
            return;
        };
        let Some(input) = view.input(cx).filter(|_| view.pending.is_none()) else
        {
            return;
        };
        let (path, preview) = (path.clone(), preview.clone());
        let token = Uuid::new_v4();
        view.pending = Some(token);
        view.submitted = Some(input.clone());
        view.result = None;
        cx.spawn(async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move { input.lookup(&preview, &path) }).await;
            let _ = entity.update(cx, |studio, cx|
            {
                if let Some(view) = studio.recovery.as_mut().and_then(|r| r.authority.as_mut())
                    .filter(|view| view.pending == Some(token))
                {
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
