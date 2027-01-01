//! @brief 설치 환경의 외부 STEP 등록과 기존 물체의 배치 편집을 별도로 검토하고 저장한다.

use super::{Pane, Workspace, control, label, named_control, section_title};
use crate::scroll_target::Target;
use departure::Departure;
use draft::Draft;
use gpui::{Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window};
use inspection::Inspection;
use step_import::Import;
use model::{Review, Source};
use serde_json::Value;
use uuid::Uuid;

mod comparison;
mod departure;
mod draft;
mod inspection;
mod model;
mod panels;
mod step_import;
mod view;

#[cfg(test)]
mod tests;

/// @brief 원본 재검사, 미적용 초안, 검토한 명령과 이미 적용한 개정을 구별한다.
pub(super) struct PartEditor
{
    title: SharedString,
    source: Source,
    draft: Draft,
    inspection: Inspection,
    import: Option<Import>,
    review: Option<Review>,
    applied: Option<Uuid>,
    published: Option<Value>,
    error: Option<String>,
    departure: Option<departure::Confirmation>,
    leave_scroll: ScrollHandle,
    return_focus: Option<FocusHandle>,
    record_targets: Vec<Target>,
    inspection_target: Target,
    action_focus: FocusHandle,
    stay_focus: FocusHandle,
    scroll: ScrollHandle,
}

impl PartEditor
{
    /// @brief 검토 중인 입력이나 미저장 개정이 있으면 현재 화면을 유지한다.
    pub(super) fn prepare_switch(&mut self, cx: &mut Context<Workspace>) -> bool
    {
        if self.departure.is_some()
        {
            return false;
        }
        if self.block_import_departure(cx)
        {
            return false;
        }
        let unchanged = self.draft.current(cx).as_ref().ok() == Some(&self.source.fields);
        super::physical_navigation::can_leave(unchanged, self.review.is_some(), self.applied.is_some(),
            &mut self.error, cx)
    }

    /// @brief 설정 화면을 여러 번 옮겨도 처음 진입한 설계 도구로 초점을 되돌린다.
    pub(super) fn into_origin(self) -> Option<FocusHandle>
    {
        self.return_focus
    }

    /// @brief 물체별 초안은 저장한 배치로 시작하고 재검사 결과는 공유하지 않는다.
    fn new(source: Source, title: SharedString, return_focus: Option<FocusHandle>,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scroll = ScrollHandle::new();
        let draft = Draft::new(&source.fields, &scroll, window, cx);
        let record_targets = model::rows(&source.report["records"]["part"]).iter().enumerate()
            .map(|(index, _)|
            {
                let handle = cx.focus_handle().tab_index(index as isize + 1).tab_stop(true);
                Target::new(handle, window, cx)
            }).collect();
        let inspection = cx.focus_handle().tab_index(18).tab_stop(true);
        let editor = Self
        {
            record_targets,
            inspection_target: Target::new(inspection, window, cx),
            title,
            source,
            draft,
            inspection: Inspection::Idle,
            import: None,
            review: None,
            applied: None,
            published: None,
            error: None,
            departure: None,
            leave_scroll: ScrollHandle::new(),
            return_focus,
            action_focus: cx.focus_handle().tab_index(30).tab_stop(true),
            stay_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            scroll,
        };
        editor.focus_current(window, cx);
        editor
    }

    /// @brief 검토 중에는 적용 버튼으로, 입력 중에는 마지막으로 다룬 칸으로 돌아간다.
    fn focus_current(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.source.id.is_none() || self.review.is_some() || self.import.is_some() || self.applied.is_some()
        {
            self.action_focus.focus(window, cx);
        }
        else
        {
            self.draft.focus(window, cx);
        }
    }
}

impl Workspace
{
    /// @brief 설계 탐색과 명령 찾기에서 같은 검토 흐름을 연다.
    pub(super) fn part_editor_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        self.physical_entry(super::physical_navigation::Page::Part, "open-part-editor",
            Self::open_part_editor, cx)
    }

    /// @brief 저장본을 기준으로 하며 다른 미완료 편집 위에 열지 않는다.
    pub(super) fn open_part_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.part_editor.is_some()
        {
            return;
        }
        if self.pane != Pane::Design || self.design_is_editing()
        {
            self.error = Some("설계에서 열린 편집을 마친 뒤 외부 물체를 여십시오.".to_owned());
        }
        else if self.project.head() != self.project.saved_revision()
        {
            self.error = Some("현재 개정을 먼저 저장하십시오.".to_owned());
        }
        else
        {
            match Source::open(&self.project, None)
            {
                Ok(source) =>
                {
                    self.cancel_board_drag(cx);
                    self.part_editor = Some(PartEditor::new(source, self.title.clone(), window.focused(cx), window, cx));
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }

    /// @brief 선택 변경이 확인된 경우에만 다른 물체의 입력을 만든다.
    fn select_part(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.applied.is_some() || editor.import.is_some()
        {
            return;
        }
        match Source::open(&self.project, Some(id))
        {
            Ok(source) =>
            {
                *editor = PartEditor::new(source, self.title.clone(), editor.return_focus.clone(), window, cx);
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 검토 중에는 입력을 잠그고 원래 개정과 같은 대상의 변경 사본을 제시한다.
    fn preview_part(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.review.is_some() || editor.import.is_some() || editor.applied.is_some()
        {
            return;
        }
        match editor.draft.current(cx).and_then(|fields| editor.source.review(&self.project, fields))
        {
            Ok(review) =>
            {
                editor.review = Some(review);
                editor.error = None;
                editor.scroll.set_offset(Default::default());
                editor.focus_current(window, cx);
            }
            Err(error) =>
            {
                editor.error = Some(error.to_string());
                if let Ok(fields) = editor.draft.current(cx)
                {
                    if fields.reason.trim().is_empty() && fields != editor.source.fields
                    {
                        editor.draft.reason.focus(window, cx);
                    }
                    else if let Some(index) = fields.invalid_pose()
                    {
                        editor.error = Some(format!("{}에 유한한 숫자를 입력하거나 미정이면 비우십시오.", model::POSE[index].1));
                        editor.draft.pose[index].focus(window, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// @brief 검토한 명령만 적용하고 후속 조회에 실패해도 적용 개정은 기억한다.
    fn apply_part(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        let Some(review) = &editor.review else
        {
            return;
        };
        if editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        match editor.draft.current(cx).and_then(|fields| review.apply(&mut self.project, &fields))
        {
            Ok(receipt) =>
            {
                let id = editor.source.id;
                self.publish_part(receipt.new_revision, id, window, cx);
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 기존 물체와 새 물체 모두 실제 적용한 개정과 ID로 조회하고 저장 재시도를 허용한다.
    fn publish_part(&mut self, revision: Uuid, id: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        editor.applied = Some(revision);
        editor.error = None;
        editor.scroll.set_offset(Default::default());
        editor.focus_current(window, cx);
        if matches!(editor.inspection, Inspection::Running(_))
        {
            editor.inspection = Inspection::Idle;
        }
        match id
        {
            Some(id) =>
            {
                match self.project.desktop_physical_setup(revision, "part", Some(id), false)
                {
                    Ok(report) => editor.published = Some(report),
                    Err(error) => editor.error = Some(error.to_string()),
                }
            }
            None => editor.error = Some("적용한 개정의 물체 ID를 확인할 수 없습니다.".to_owned()),
        }
        if let Err(error) = self.sync_design(false)
            && let Some(editor) = &mut self.part_editor
        {
            editor.error = Some(error.to_string());
        }
    }

    /// @brief 저장 재시도에는 외부 물체 편집을 다시 전달하지 않는다.
    fn save_part(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.block_import_departure(cx)
        {
            return;
        }
        match editor.applied
        {
            None => editor.error = Some("배치 변경을 검토하고 적용한 뒤 저장하십시오.".to_owned()),
            Some(revision) if revision != self.project.head() =>
            {
                editor.error = Some("현재 개정이 다릅니다. 설계에서 적용한 개정을 확인하십시오.".to_owned());
            }
            Some(_) =>
            {
                match self.finish_edit()
                {
                    Ok(()) => self.finish_part(window, cx),
                    Err(error) =>
                    {
                        if let Some(editor) = &mut self.part_editor
                        {
                            editor.error = Some(error.to_string());
                        }
                    }
                }
            }
        }
        cx.notify();
    }
}
