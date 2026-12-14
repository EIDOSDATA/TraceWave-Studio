//! @brief 새 STEP 원본을 비동기로 검토한 뒤 사용자가 선택한 설치 시나리오에 한 번만 등록한다.

use super::draft::Input;
use super::model::rows;
use super::{Inspection, PartEditor, Workspace};
use gpui::{App, Context, PathPromptOptions, Window};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tracewave_core::{DesktopStepReview, Error, Result, native_cad_worker};
use uuid::Uuid;

mod view;

/// @brief 파일 선택과 원본 검사를 요청 ID로 구분하고 등록 후에는 검토 권한을 폐기한다.
pub(super) enum Import
{
    Choosing(Uuid),
    Inspecting(Uuid),
    Ready(Box<Registration>),
    Failed,
    Registered,
}

/// @brief 검토한 원본, 새 이름과 변경 사유는 기존 물체의 입력과 섞지 않는다.
pub(super) struct Registration
{
    proof: DesktopStepReview,
    name: Input,
    reason: Input,
    scenario: Option<Uuid>,
}

/// @brief 활성 시나리오 또는 유일한 시나리오만 미리 선택한다. 활성 상태는 변경하지 않는다.
pub(super) fn initial_scenario(report: &Value) -> Option<Uuid>
{
    let choices = rows(&report["records"]["scenario"]);
    choices.iter().find(|row| row["id"] == report["active_scenario_id"] || choices.len() == 1)
        .and_then(|row| row["id"].as_str()?.parse().ok())
}

/// @brief 파일명에서 마지막 확장자만 제거하며 등록할 이름은 사용자가 변경할 수 있다.
pub(super) fn suggested_name(report: &Value) -> String
{
    report["name"].as_str().and_then(|name| Path::new(name).file_stem())
        .and_then(|stem| stem.to_str()).unwrap_or_default().to_owned()
}

/// @brief 가져오기 직후의 추천 이름과 시나리오를 기준으로 사용자가 수정한 원문을 비교한다.
pub(super) fn registration_changed(source: &Value, proof: &Value, name: &str, reason: &str, scenario: Option<Uuid>) -> bool
{
    name != suggested_name(proof) || !reason.is_empty() || scenario != initial_scenario(source)
}

impl Registration
{
    /// @brief 등록 취소를 철회하면 현재 입력을 그대로 두고 이름으로 돌아간다.
    pub(super) fn focus_name(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.name.focus(window, cx);
    }
}

impl PartEditor
{
    /// @brief 조합 중인 글자는 확정된 변경이나 폐기 의사로 처리하지 않는다.
    pub(super) fn import_changed(&self, cx: &App) -> Result<bool>
    {
        let Some(Import::Ready(draft)) = &self.import else
        {
            return Ok(false);
        };
        let name = draft.name.value(cx)?;
        let reason = draft.reason.value(cx)?;
        Ok(registration_changed(&self.source.report, draft.proof.report(), &name, &reason, draft.scenario))
    }

    /// @brief 조합 중인 글자와 검토한 원본은 명시적인 취소 또는 등록까지 유지한다.
    pub(super) fn block_import_departure(&mut self, cx: &mut Context<Workspace>) -> bool
    {
        if self.import.is_some() && self.applied.is_none()
        {
            self.error = Some("새 STEP을 등록하거나 가져오기를 취소한 뒤 계속하십시오.".to_owned());
            cx.notify();
            return true;
        }
        false
    }

    /// @brief 이전 파일 검토가 뒤늦게 완료되어도 새로 선택한 파일을 덮어쓰지 않는다.
    fn finish_import_check(&mut self, token: Uuid, result: Result<DesktopStepReview>,
        window: &mut Window, cx: &mut Context<Workspace>)
    {
        if !matches!(self.import, Some(Import::Inspecting(id)) if id == token)
        {
            return;
        }
        self.error = None;
        self.import = Some(match result
        {
            Ok(proof) =>
            {
                let name = Input::new("import-name", "새 물체 이름", suggested_name(proof.report()), 20,
                    &self.scroll, window, cx);
                let reason = Input::new("import-reason", "등록 사유", String::new(), 21, &self.scroll, window, cx);
                name.focus(window, cx);
                Import::Ready(Box::new(Registration
                {
                    proof,
                    name,
                    reason,
                    scenario: initial_scenario(&self.source.report),
                }))
            }
            Err(error) =>
            {
                self.error = Some(error.to_string());
                Import::Failed
            }
        });
        cx.notify();
    }
}

impl Workspace
{
    /// @brief 고치던 물체가 있으면 기존 검토를 완료하거나 입력을 되돌릴 때까지 보존한다.
    pub(super) fn choose_step_import(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.import.is_some() || editor.review.is_some() || editor.applied.is_some()
        {
            return;
        }
        let error = if editor.draft.current(cx).as_ref().ok() != Some(&editor.source.fields)
        {
            Some("편집 중인 배치를 저장하거나 입력을 되돌린 뒤 가져오십시오.".to_owned())
        }
        else if matches!(editor.inspection, Inspection::Running(_))
        {
            Some("봉인 원본의 재검사가 끝난 뒤 가져오십시오.".to_owned())
        }
        else if rows(&editor.source.report["records"]["scenario"]).is_empty()
        {
            let Some(mut previous) = self.part_editor.take() else
            {
                return;
            };
            let origin = super::super::scenario_editor::Origin::Part;
            if let Err(error) = self.open_first_scenario(origin, window, cx)
            {
                previous.error = Some(error.to_string());
                previous.focus_current(window, cx);
                self.part_editor = Some(previous);
            }
            else if let Some(next) = &mut self.scenario_editor
            {
                next.set_creation_origin_focus(previous.return_focus);
            }
            cx.notify();
            return;
        }
        else if !native_cad_worker().is_some_and(|worker| worker.is_file())
        {
            Some("환경 설정에서 OCCT 작업자 실행 파일을 지정하십시오.".to_owned())
        }
        else
        {
            None
        };
        editor.error = error;
        if editor.error.is_some()
        {
            cx.notify();
            return;
        }
        let token = Uuid::new_v4();
        editor.import = Some(Import::Choosing(token));
        editor.scroll.set_offset(Default::default());
        let chooser = cx.prompt_for_paths(PathPromptOptions
        {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("외부 STEP 원본 선택 (.step, .stp)".into()),
        });
        cx.spawn_in(window, async move |entity, cx|
        {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    workspace.inspect_selected_step(token, chosen, window, cx);
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 선택한 원본을 고정한 뒤 OCCT를 별도 실행하고 개정과 요청이 남아 있을 때만 결과를 표시한다.
    fn inspect_selected_step(&mut self, token: Uuid, chosen: std::result::Result<Option<PathBuf>, String>,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if !matches!(editor.import, Some(Import::Choosing(id)) if id == token)
        {
            return;
        }
        let path = match chosen
        {
            Ok(Some(path)) => path,
            other =>
            {
                editor.import = None;
                editor.error = other.err();
                editor.focus_current(window, cx);
                cx.notify();
                return;
            }
        };
        editor.import = Some(Import::Inspecting(token));
        editor.action_focus.focus(window, cx);
        let project = self.project.id();
        let revision = editor.source.revision;
        let job = native_cad_worker().ok_or(Error::Unsupported("OCCT 작업자 경로를 지정하십시오."))
            .and_then(|worker| self.project.prepare_desktop_step_import(revision, &path, &worker));
        let inspect = match job
        {
            Ok(inspect) => inspect,
            Err(error) =>
            {
                editor.finish_import_check(token, Err(error), window, cx);
                return;
            }
        };
        cx.spawn_in(window, async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move
            {
                inspect()
            }).await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    let Some(editor) = &mut workspace.part_editor else
                    {
                        return;
                    };
                    let result = if workspace.project.id() == project && workspace.project.head() == revision
                    {
                        result
                    }
                    else
                    {
                        Err(Error::Conflict("검사 중 프로젝트 또는 개정이 바뀌었습니다. 다시 가져오십시오."))
                    };
                    editor.finish_import_check(token, result, window, cx);
                });
            });
        }).detach();
        cx.notify();
    }

    /// @brief 입력이 없거나 폐기를 확인한 뒤에만 검토 권한을 버리고 기존 물체의 선택과 배치를 복원한다.
    pub(super) fn discard_step_import(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.applied.is_some() || editor.import.is_none() || editor.import_changed(cx).is_err()
        {
            return;
        }
        editor.import = None;
        editor.error = None;
        editor.scroll.set_offset(Default::default());
        editor.focus_current(window, cx);
        cx.notify();
    }

    /// @brief 검토에 사용한 파일과 작업자를 코어에서 재확인하고 저장은 별도 요청으로 처리한다.
    fn register_step_import(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.part_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.applied.is_some()
        {
            return;
        }
        let Some(Import::Ready(draft)) = &editor.import else
        {
            return;
        };
        let result = (||
        {
            let worker = native_cad_worker().ok_or(Error::Unsupported("OCCT 작업자 경로를 지정하십시오."))?;
            let scenario = draft.scenario.ok_or(Error::Schema("새 물체의 설치 시나리오를 선택하십시오."))?;
            let name = draft.name.value(cx)?;
            let reason = draft.reason.value(cx)?;
            if name.trim().is_empty() || reason.trim().is_empty()
            {
                return Err(Error::Schema("새 물체 이름과 등록 사유를 모두 입력하십시오."));
            }
            self.project.apply_desktop_step_import(&draft.proof, &worker, scenario, &name, &reason)
        })();
        match result
        {
            Ok(receipt) =>
            {
                editor.import = Some(Import::Registered);
                self.publish_part(receipt.new_revision, receipt.changed_ids.first().copied(), window, cx);
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }
}
