//! @brief 파일 대화상자에서 돌아와도 현재 열린 도체와 개정에 속한 요청만 처리한다.

use super::*;

#[derive(Clone, Copy)]
enum Action
{
    Read(&'static str),
    Save,
}

impl Workspace
{
    /// @brief 원래 개정에 대한 대조 요청을 한 번만 시작한다.
    pub(super) fn choose_source_file(&mut self, role: &'static str, window: &mut Window, cx: &mut Context<Self>)
    {
        self.source_dialog(Action::Read(role), window, cx);
    }

    /// @brief 사용자가 새 대상 위치를 정한 경우에만 검증한 원문의 사본을 기록한다.
    pub(super) fn save_source_file(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.source_dialog(Action::Save, window, cx);
    }

    /// @brief 같은 속성 초안에서 취소한 뒤 새로 연 출처 창에는 이전 응답을 적용하지 않는다.
    fn source_dialog(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let Some(view) = editor.source.as_mut().filter(|view| view.picking.is_none()) else
        {
            return;
        };
        let command = editor.command;
        let geometry = editor.geometry;
        let request = Uuid::new_v4();
        let selection = match action
        {
            Action::Read(role) =>
            {
                let title = if role == "pdf" { "대조할 PDF 선택" } else { "대조할 원본 ZIP 선택" };
                let prompt = cx.prompt_for_paths(PathPromptOptions {
                    files: true, directories: false, multiple: false, prompt: Some(title.into()),
                });
                cx.spawn(async move |_, _|
                {
                    match prompt.await
                    {
                        Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                        Ok(Err(error)) => Err(error.to_string()),
                        Err(_) => Ok(None),
                    }
                })
            }
            Action::Save =>
            {
                let Some(name) = view.reader.save_name() else
                {
                    return;
                };
                let prompt = cx.prompt_for_new_path(Path::new(""), Some(name));
                cx.spawn(async move |_, _|
                {
                    match prompt.await
                    {
                        Ok(Ok(path)) => Ok(path),
                        Ok(Err(error)) => Err(error.to_string()),
                        Err(_) => Ok(None),
                    }
                })
            }
        };
        let frame = view.frame;
        view.picking = Some(request);
        cx.spawn_in(window, async move |entity, cx|
        {
            let chosen = selection.await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    let Some(view) = workspace.geometry_properties.as_mut()
                        .filter(|editor| editor.command == command && editor.geometry == geometry)
                        .and_then(|editor| editor.source.as_mut()).filter(|view| view.picking == Some(request)) else
                    {
                        return;
                    };
                    view.picking = None;
                    if !frame.accepts(workspace)
                    {
                        cx.notify();
                        return;
                    }
                    let Some(view) = workspace.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut()) else
                    {
                        return;
                    };
                    view.frame = Frame::new();
                    let project = &workspace.project;
                    match (action, chosen)
                    {
                        (Action::Read(role), Ok(Some(path))) =>
                        {
                            view.page = Page::Values;
                            view.load_source(project, geometry, path, role, window, cx);
                        }
                        (Action::Save, Ok(Some(path))) =>
                        {
                            view.notice = Some(view.reader.save(project, view.revision, geometry, &path));
                            view.reader.focus.focus(window, cx);
                        }
                        (_, outcome) =>
                        {
                            view.notice = Some(match outcome
                            {
                                Err(message) => (message, true),
                                _ => ("파일 선택을 취소했습니다. 이전 대조와 편집값을 보존했습니다.".to_owned(), false),
                            });
                            match action
                            {
                                Action::Read(_) => view.pdf_focus.focus(window, cx),
                                Action::Save => view.reader.focus.focus(window, cx),
                            }
                        }
                    }
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 같은 ZIP의 역할을 바꾸거나 실패 전 원본으로 돌아갈 때도 현재 파일을 다시 읽는다.
    pub(super) fn recheck_source(&mut self, role: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let Some(view) = editor.source.as_mut().filter(|view| view.picking.is_none()) else
        {
            return;
        };
        if view.page == Page::Values && let Some((path, previous)) = view.reader.original()
        {
            view.load_source(&self.project, editor.geometry, path, role.unwrap_or(previous), window, cx);
            cx.notify();
        }
    }
}
