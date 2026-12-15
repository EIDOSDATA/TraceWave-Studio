//! @brief 저장 전 작업자 재검사, 사용자 설정 충돌 확인과 새 작업에 대한 적용을 순서대로 처리한다.

use super::{EnvironmentView, Notice, Section};
use crate::environment::diagnosis::Outcome;
use gpui::{Context, Window};
use tracewave_core::DesktopRuntimePaths;

impl EnvironmentView
{
    /// @brief 저장에 성공한 후보만 이후 작업의 실행 경로에 적용한다.
    pub(super) fn save_worker_paths(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.refresh_paths()
        {
            cx.notify();
            return;
        }
        if self.section != Section::Paths || !self.can_close() || !self.runtime.can_save()
        {
            return;
        }
        let (Some(directory), Some(expected)) = (self.runtime.directory.clone(), self.runtime.saved.clone()) else
        {
            return;
        };
        let Some(verified) = self.runtime.checked.take() else
        {
            return;
        };
        self.check_focus.focus(window, cx);
        self.body_scroll.set_offset(Default::default());
        let changed = self.probe.begin_save();
        self.runtime.notice = Notice::Idle;
        cx.spawn(async move |entity, cx|
        {
            let (draft, effective, check, result) = cx.background_executor().spawn(async move
            {
                let effective = verified.effective.clone();
                let check = effective.check();
                let result = if verified.selection.resolve() != effective || changed.load(std::sync::atomic::Ordering::Acquire)
                {
                    Err(Notice::Failed("재검사 중 자동 검색 경로가 바뀌어 저장하지 않았습니다. 다시 검사하십시오.".to_owned()))
                }
                else if let Some(worker) = verified.changed_workers(&expected, &effective, &check)
                {
                    Err(Notice::Failed(format!("{worker} 경로나 응답이 바뀌어 저장하지 않았습니다. 다시 검사하십시오.")))
                }
                else
                {
                    Notice::saved(verified.selection.save_if_unchanged(&directory, &expected))
                };
                (verified.selection, effective, check, result)
            }).await;
            let _ = entity.update(cx, |view, cx|
            {
                view.probe.finish();
                let connected = check.cad.is_ok() && check.openems.is_ok();
                let outcome = match &result
                {
                    Ok(()) => Outcome::Saved,
                    Err(error) => Outcome::Rejected(error.rejection_reason()),
                };
                view.record(effective.clone(), check, outcome);
                view.runtime.notice = match result
                {
                    Ok(()) =>
                    {
                        draft.clone().apply_to_desktop();
                        view.paths = DesktopRuntimePaths::read();
                        view.runtime.saved = Some(draft);
                        cx.refresh_windows();
                        if view.paths != effective || view.probe.changed()
                        {
                            view.applied.expire();
                            Notice::Failed("설정은 저장했습니다. 자동 검색 경로가 바뀌어 적용 경로 검사가 필요합니다.".to_owned())
                        }
                        else if connected
                        {
                            Notice::Status("작업자 경로를 저장하고 적용했습니다.".to_owned())
                        }
                        else
                        {
                            Notice::Failed("경로 선택을 저장했습니다. 응답을 확인하지 못한 작업자가 있습니다.".to_owned())
                        }
                    }
                    Err(error) => error,
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
