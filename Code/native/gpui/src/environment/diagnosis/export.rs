//! @brief 선택한 시각의 실제 두 응답을 새 JSON에만 기록하고 취소·충돌 뒤 저장 명령으로 초점을 돌린다.

use crate::environment::{EnvironmentView, Section, controls::command, layout::Palette};
use crate::recent_projects::display_path;
use gpui::{Context, Div, Stateful, Window, prelude::*};
use std::path::Path;

impl EnvironmentView
{
    /// @brief 아래쪽 명령은 연결 검사와 구분되며 진단 기록이 있을 때만 표시한다.
    pub(in crate::environment) fn diagnostic_save_button(&self, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        command("environment-diagnostic-save".into(), "기록 저장", 22, palette, cx,
            |view, window, cx| view.save_diagnostic(window, cx))
            .aria_label("선택한 기록 저장").track_focus(&self.diagnosis_controls.save)
    }

    /// @brief 저장 창을 열기 전에 보고 있던 기록을 고정한다. 경로 설정을 쓰거나 작업자를 다시 호출하지 않는다.
    fn save_diagnostic(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Diagnosis || self.diagnosis.saving || self.runtime.busy() || self.checking
        {
            return;
        }
        let Some(record) = self.diagnosis.current().cloned() else
        {
            return;
        };
        self.diagnosis.saving = true;
        self.diagnosis.notice = Some(("진단 기록의 저장 위치를 선택하십시오.".to_owned(), false));
        let chooser = cx.prompt_for_new_path(Path::new(""), Some("tracewave-runtime-diagnostics.json"));
        cx.spawn_in(window, async move |entity, cx|
        {
            let notice = match chooser.await
            {
                Ok(Ok(Some(path))) => cx.background_executor().spawn(async move
                {
                    match record.check.save_report(&path, &record.paths, record.scope.code(), env!("CARGO_PKG_VERSION"))
                    {
                        Ok(()) => (format!("진단 기록을 저장했습니다. {} · {} · {}",
                            record.check.checked_at, record.scope.caption(), display_path(&path)), false),
                        Err(error) => (error.to_string(), true),
                    }
                }).await,
                Ok(Err(error)) => (error.to_string(), true),
                _ => ("진단 기록 저장을 취소했습니다.".to_owned(), false),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |view, cx|
                {
                    view.diagnosis.saving = false;
                    view.diagnosis.notice = Some(notice);
                    if view.section == Section::Diagnosis
                    {
                        view.body_scroll.set_offset(Default::default());
                        view.diagnosis_controls.save.focus(window, cx);
                    }
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }
}
