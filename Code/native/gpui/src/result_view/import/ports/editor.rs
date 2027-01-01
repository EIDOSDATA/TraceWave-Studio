//! @brief 원문 순서의 파일 포트마다 프로젝트 급전과 자료 기준면의 입력을 독립적으로 보존한다.

use super::super::{FocusHandle, FocusTarget, ReviewState, Tab, Window, Workspace, visit::Editing};
use super::{Draft, Links, Project, Uuid, array, links::duplicated};
use crate::result_view::measurement::editor::Input;
use gpui::{App, Context, ScrollHandle};
use tracewave_core::Result;

/// @brief 현재 편집 개정의 실제 급전과 그 개정에 저장된 설계 기준면이다.
pub(super) struct Feed
{
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) plane: Option<String>,
}

/// @brief 설계 기준면으로 전환해도 이전에 직접 쓴 자료 기준면을 보존한다.
pub(super) struct Assignment
{
    pub(super) id: Option<Uuid>,
    pub(super) plane: Input,
    pub(super) use_design: bool,
}

/// @brief 취소 전에는 검토를 완료한 원래 후보와 명령을 교체하지 않는다.
pub(in crate::result_view::import) struct Editor
{
    pub(super) source: Uuid,
    pub(super) revision: Uuid,
    pub(super) index: usize,
    pub(super) items: Vec<Assignment>,
    pub(super) feeds: Vec<Feed>,
    pub(super) error: Option<String>,
    pub(super) focus: [FocusTarget; 7],
}

impl Editor
{
    /// @brief 지금 열린 개정의 포트 이름과 UUID를 같이 읽고 순번으로 연결을 추측하지 않는다.
    fn new(
        project: &Project, draft: &Draft, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Result<Self>
    {
        let revision = project.head();
        let document = project.read_revision(revision)?;
        let feeds = array(&document["ports"]).iter().map(|port|
        {
            let id = port["id"].as_str().and_then(|value| Uuid::parse_str(value).ok())
                .ok_or(tracewave_core::Error::Integrity("프로젝트 급전의 ID를 확인할 수 없습니다."))?;
            Ok(Feed
            {
                id,
                name: port["name"].as_str().unwrap_or("이름 미지정").to_owned(),
                plane: port["reference_plane"].as_str().filter(|text| !text.trim().is_empty()).map(str::to_owned),
            })
        }).collect::<Result<Vec<_>>>()?;
        if draft.port_count() == 0
        {
            return Err(tracewave_core::Error::Integrity("파일 포트 순서를 확인할 수 없습니다."));
        }
        let items = (0..draft.port_count()).map(|index|
        {
            let initial = draft.links.planes.get(index).cloned().flatten().unwrap_or_default();
            Assignment
            {
                id: draft.links.ids.get(index).copied().flatten(),
                plane: Input::new(format!("import-port-plane-{index}"), format!("P{} 자료 기준면 · 비우면 원문 유지", index + 1),
                    initial, 85, scroll, window, cx),
                use_design: false,
            }
        }).collect();
        Ok(Self
        {
            source: draft.command,
            revision,
            index: 0,
            items,
            feeds,
            error: None,
            focus: [80, 81, 82, 83, 84, 86, 87].map(|order| FocusTarget::new(order, window, cx)),
        })
    }

    /// @brief 같은 파일 포트에서 급전을 해제하거나 설계 기준면으로 바꾸기 전의 조작을 구분한다.
    pub(in crate::result_view::import) fn position(&self) -> Editing
    {
        let item = &self.items[self.index];
        Editing::Port
        {
            index: self.index,
            feed: item.id,
            use_design: item.use_design,
            rejected: self.error.is_some(),
        }
    }

    /// @brief 아직 확정하지 않은 기준면이 있는 동안에는 다른 포트로 이동하지 않는다.
    pub(in crate::result_view::import) fn composing(&self, cx: &App) -> bool
    {
        self.items.iter().any(|item| item.plane.value(cx).is_err())
    }

    /// @brief 원문 선택이 바뀐 뒤 예전 편집기의 명령이 새 후보를 덮어쓰지 않게 한다.
    pub(in crate::result_view::import) fn refocus(&self) -> FocusHandle
    {
        self.focus[0].handle()
    }

    /// @brief 기준면 선택은 사용자가 직접 요청한 경우에만 설계 값을 사용한다.
    pub(super) fn feed(&self, index: usize) -> Option<&Feed>
    {
        let id = self.items[index].id?;
        self.feeds.iter().find(|feed| feed.id == id)
    }

    /// @brief 중복된 급전이나 미완성 한글을 저장 후보에 전달하지 않는다.
    fn collect(&self, cx: &App) -> std::result::Result<Links, String>
    {
        let ids = self.items.iter().map(|item| item.id).collect::<Vec<_>>();
        if let Some((first, second)) = duplicated(&ids)
        {
            return Err(format!("E_CONFLICT 파일 P{}과 P{}에 같은 프로젝트 급전을 지정했습니다.", first + 1, second + 1));
        }
        let mut planes = Vec::new();
        for (index, item) in self.items.iter().enumerate()
        {
            let plane = if item.use_design
            {
                Some(self.feed(index).and_then(|feed| feed.plane.clone())
                    .ok_or_else(|| format!("P{}의 설계 기준면을 확인하십시오.", index + 1))?)
            }
            else
            {
                let text = item.plane.value(cx).map_err(|error| error.to_string())?;
                (!text.is_empty()).then(|| text.to_owned())
            };
            planes.push(plane);
        }
        Ok(Links { ids, planes })
    }

    /// @brief 개정이 달라지거나 다시 검토한 후보에 진단이 있으면 원래 검토와 편집 입력을 모두 유지한다.
    fn checked(&self, draft: &Draft, project: &Project, cx: &App) -> std::result::Result<Draft, String>
    {
        if draft.command != self.source || project.head() != self.revision || draft.invalidated
        {
            return Err("E_CONFLICT 파일이나 편집 개정이 달라졌습니다. 대응을 다시 확인하십시오.".to_owned());
        }
        let links = self.collect(cx)?;
        let mut updated = Draft::checked(project, draft.source.clone(), draft.format.clone(), links)
            .map_err(|error| error.to_string())?;
        if !updated.eligible()
        {
            let issue = &updated.review["issues"][0];
            return Err(format!("{} {}", issue["code"].as_str().unwrap_or("검토 실패"),
                issue["message"].as_str().unwrap_or("포트와 기준면 대응을 다시 확인하십시오.")));
        }
        updated.channel = draft.channel;
        updated.mapping_offset = draft.mapping_offset;
        updated.samples = draft.samples.clone();
        updated.ports = draft.ports.clone();
        Ok(updated)
    }
}

/// @brief 정상 후보나 개정이 바뀐 후보의 급전 연결을 다시 확인한다.
pub(in crate::result_view::import) fn open(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view, project|
    {
        let import = &mut view.import;
        if view.tab != Tab::Import || !matches!(import.state(project), ReviewState::Ready | ReviewState::Stale)
        {
            return None;
        }
        match Editor::new(project, import.draft.as_ref()?, &scroll, window, cx)
        {
            Ok(editor) =>
            {
                let focus = editor.refocus();
                import.port_editor = Some(editor);
                Some(focus)
            }
            Err(error) =>
            {
                import.notice = Some((error.to_string(), true));
                Some(import.ports_focus.handle())
            }
        }
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window, cx);
    }
    cx.notify();
}

/// @brief 새 급전과 기준면을 검토만 하고 실제 등록은 별도 사용자 명령으로 남긴다.
pub(super) fn review(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let focus = workspace.update_results(|view, project|
    {
        let import = &mut view.import;
        if view.tab != Tab::Import
        {
            return None;
        }
        let editor = import.port_editor.as_mut()?;
        match editor.checked(import.draft.as_ref()?, project, cx)
        {
            Ok(draft) =>
            {
                import.draft = Some(draft);
                import.port_editor = None;
                import.notice = Some(("파일 순서대로 급전과 기준면을 다시 검토했습니다. 등록 전입니다.".to_owned(), false));
                Some(import.ports_focus.handle())
            }
            Err(error) =>
            {
                editor.error = Some(error);
                Some(editor.refocus())
            }
        }
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window, cx);
    }
    cx.notify();
}
