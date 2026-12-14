//! @brief 선택한 시각의 실제 두 응답을 새 JSON에만 기록하고 취소·충돌 뒤 저장 명령으로 초점을 돌린다.

use crate::environment::{EnvironmentView, Section, layout::Palette};
use crate::recent_projects::display_path;
use gpui::{Context, Div, Stateful, Window, prelude::*};
use std::path::Path;

/// @brief 기존 보고서를 건드리지 않았음을 알리고 다른 이름으로 다시 저장할 수 있게 안내한다.
pub(super) fn export_error(error: tracewave_core::Error) -> String
{
    if let tracewave_core::Error::Io(reason) = &error
        && reason.kind() == std::io::ErrorKind::AlreadyExists
    {
        let code = reason.raw_os_error().map_or_else(String::new, |code| format!(" · 오류 {code}"));
        return format!("기존 파일을 유지했습니다. 다른 이름으로 저장하십시오.{code}");
    }
    error.to_string()
}

impl EnvironmentView
{
    /// @brief 아래쪽 명령은 연결 검사와 구분되며 진단 기록이 있을 때만 표시한다.
    pub(in crate::environment) fn diagnostic_save_button(&self, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let label = self.diagnosis.current().map_or_else(|| "선택한 기록 저장".to_owned(), super::Record::save_label);
        self.bound_command("environment-diagnostic-save".into(), "선택 기록 저장", 22, palette, cx,
            |view, window, cx| view.save_diagnostic(window, cx))
            .aria_label(label).track_focus(&self.diagnosis_controls.save)
    }

    /// @brief 저장 창을 열기 전에 보고 있던 기록을 고정한다. 경로 설정을 쓰거나 작업자를 다시 호출하지 않는다.
    fn save_diagnostic(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Diagnosis || !self.can_close()
        {
            return;
        }
        let Some(record) = self.diagnosis.current().cloned() else
        {
            return;
        };
        self.probe.invalidate();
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
                        Err(error) => (export_error(error), true),
                    }
                }).await,
                Ok(Err(error)) => (error.to_string(), true),
                _ => ("진단 기록 저장을 취소했습니다.".to_owned(), false),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |view, cx|
                {
                    view.probe.invalidate();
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
