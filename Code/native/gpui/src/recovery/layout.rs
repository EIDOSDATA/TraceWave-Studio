//! @brief 저장본 및 보존 ZIP의 검토 본문과 승인할 동작을 분리하고 영수증 조회를 유지한다.

use super::*;
use super::comparison::Choice;
use gpui::KeyDownEvent;
use crate::workspace::dialog_control;

impl RecoveryView
{
    /// @brief 저장본과 복구 후보의 차이 및 가능한 복구 작업을 표시한다.
    pub(crate) fn render(&self, picking: bool, error: Option<&str>, cx: &mut Context<Studio>) -> Div
    {
        let heading = div().flex().flex_none().items_center().justify_between().p_2().bg(rgb(0xf1f5fa))
            .child(section_title("복구 후보 검토"))
            .when(!self.publishing, |bar|
            {
                bar.child(dialog_control("recovery-close", "닫기", 16)
                    .on_click(cx.listener(|studio, _, window, cx| studio.close_recovery(window, cx))))
            });
        let panel = div().min_h_0().w_full().max_w(px(1024.)).flex_1().max_h(px(704.)).flex().flex_col()
            .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd5deea)).text_sm().text_color(rgb(0x20344c))
            .child(heading);
        let content = if self.publishing
        {
            panel.child(status("복구 사본 저장 중"))
        }
        else if self.loading
        {
            panel.child(status("복구 자료 확인 중"))
        }
        else
        {
            panel.child(self.tools(cx))
                .child(self.review())
                .when(picking, |panel|
                {
                    let message = if self.picks_archive() { "ZIP 파일 선택 중" } else { "폴더 선택 중" };
                    panel.child(div().id("project-picker-status").accessibility_id("project-picker-status")
                        .role(Role::Status).aria_label(message).child(message))
                })
                .when_some(error, |panel, error| panel.child(alert("note-error", error.to_owned()).p_2().bg(rgb(0xffefed))))
                .child(self.actions(cx))
        };
        div().min_h_0().w_full().flex_1().flex().flex_col().items_center().justify_center()
            .child(div().id(format!("recovery-dialog-{}", self.session.id)).accessibility_id("recovery-dialog").role(Role::Dialog)
                .aria_label("저장본과 복구 후보 검토").min_h_0().w_full().flex_1().flex().flex_col().items_center()
                .justify_center().on_key_down(cx.listener(Studio::recovery_key)).child(content))
    }

    /// @brief 원본 선택·새로 고침 및 영수증 조회를 복원 동작과 분리한다.
    fn tools(&self, cx: &mut Context<Studio>) -> Div
    {
        let actions = div().flex().flex_wrap().flex_none().gap_2().p_2()
            .child(dialog_control("recovery-select-project", "프로젝트 폴더 선택", 6).track_focus(&self.pick)
                .on_click(cx.listener(Studio::choose_project)));
        self.archive.controls(actions, self.session.id, cx)
            .when(self.review_path().is_some(), |actions|
            {
                actions.child(dialog_control("recovery-refresh", "다시 읽기", 10).track_focus(&self.refresh)
                    .on_click(cx.listener(Studio::refresh_recovery)))
            })
            .when(self.session.report.is_some(), |actions|
            {
                actions.child(dialog_control("recovery-edit-authority", "편집·작업·발행 영수증 확인", 11)
                        .track_focus(&self.authority_focus)
                        .on_click(cx.listener(|studio, _, window, cx| studio.open_edit_authority(window, cx))))
            })
    }

    /// @brief 검토 항목이 길어져도 위아래의 실행 단추는 제자리에 둔다.
    fn review(&self) -> Div
    {
        let content = if let Some(report) = self.archive.render()
        {
            report
        }
        else if let Some((path, report)) = &self.session.report
        {
            comparison::render(path, report)
        }
        else if let Some(path) = &self.session.retry_path
        {
            div().flex().flex_col().gap_2()
                .child(status("비교를 중단했습니다. 원본을 확인한 뒤 ‘다시 읽기’를 누르세요."))
                .child(label("recovery-path", display_path(path)))
        }
        else
        {
            div().flex().flex_col().gap_3()
                .child(status("비교할 프로젝트 폴더나 복원할 보존 ZIP을 선택하십시오."))
                .child(label("recovery-project-policy",
                    "프로젝트 폴더에서 저장 개정과 등록된 미저장 개정의 차이를 읽습니다.".to_owned()))
                .child(label("recovery-archive-policy",
                    "보존 ZIP은 포함한 원본과 누락 목록을 먼저 확인하고 새 위치에 복원합니다.".to_owned()))
        };
        div().w_full().min_h_0().flex_1().flex().flex_col().px_3().py_1()
            .child(div().id("recovery-review").accessibility_id("recovery-review").role(Role::Group)
                .aria_label("저장 상태 검토 · Page Up과 Page Down으로 이동")
                .min_h_0().flex_1().w_full().border_1().border_color(rgb(0xffffff)).p_1()
                .track_focus(&self.comparison).focus(|style| style.border_color(rgb(0x1464ce)))
                .overflow_y_scroll().track_scroll(&self.session.scroll).child(content))
    }

    /// @brief 검증된 후보만 복구 대상으로 제시하고 기존 원본의 보존 범위를 함께 알린다.
    fn actions(&self, cx: &mut Context<Studio>) -> Div
    {
        let choice = self.session.report.as_ref().map_or(Choice::Inspect, |(_, report)| Choice::from_report(report));
        let caption = match choice
        {
            Choice::Both => "미저장 후보의 내용을 확인하세요. 원래 저장본을 유지하고 새 사본을 엽니다.",
            Choice::SavedOnly => "후보를 읽을 수 없어 정상 저장본의 별도 사본만 열 수 있습니다.",
            Choice::Original => "미저장 후보가 없습니다. 검토한 개정을 확인한 후 원본을 엽니다.",
            Choice::Inspect => "검토 중에는 기존 프로젝트와 원본 파일을 변경하지 않습니다.",
        };
        let commands = div().flex().flex_wrap().gap_2().justify_end()
            .child(dialog_control("recovery-cancel", "취소", 15)
                .on_click(cx.listener(|studio, _, window, cx| studio.close_recovery(window, cx))))
            .when(choice == Choice::Original, |bar|
            {
                bar.child(dialog_control("recovery-open-original", "원본 열기", 13).track_focus(&self.original)
                    .on_click(cx.listener(Studio::open_recovery_original)))
            })
            .when(matches!(choice, Choice::SavedOnly | Choice::Both), |bar|
            {
                bar.child(dialog_control("recovery-copy-saved", "정상 저장본 사본 열기", 13).track_focus(&self.saved_copy)
                    .on_click(cx.listener(|studio, event, window, cx|
                    {
                        studio.choose_recovery_destination(event, RecoveryCopy::Saved, window, cx);
                    })))
            })
            .when(choice == Choice::Both, |bar|
            {
                bar.child(dialog_control("recovery-copy-candidate", "복구 사본 만들어 열기", 14)
                    .track_focus(&self.copy).bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                    .on_click(cx.listener(|studio, event, window, cx|
                    {
                        studio.choose_recovery_destination(event, RecoveryCopy::Candidate, window, cx);
                    })))
            });
        div().flex_none().flex().flex_col().gap_2().p_2().border_t_1().border_color(rgb(0xd5deea))
            .child(label("recovery-policy", caption.to_owned())
                .when(matches!(choice, Choice::SavedOnly | Choice::Both), |text| text.bg(rgb(0xfff5de)).p_2()))
            .child(commands)
    }
}

impl Studio
{
    /// @brief 자식 검토 창이 닫힌 뒤 같은 명령으로 돌아오고 읽기 전용 표는 키보드로도 끝까지 확인한다.
    fn recovery_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.recovery.as_ref().filter(|view| !self.choosing_project && !view.publishing) else
        {
            return;
        };
        let key = event.keystroke.key.as_str();
        if key == "escape" && !event.is_held
        {
            self.close_recovery(window, cx);
            cx.stop_propagation();
            return;
        }
        if view.comparison.is_focused(window) && scroll_report(&view.session.scroll, key)
        {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

/// @brief 복구 비교와 영수증 표에서 초점을 유지하며 위아래가 겹치도록 한 쪽씩 이동한다.
pub(super) fn scroll_report(scroll: &gpui::ScrollHandle, key: &str) -> bool
{
    let mut offset = scroll.offset();
    let step = scroll.bounds().size.height * 0.85;
    let end = -scroll.max_offset().y;
    offset.y = match key
    {
        "pageup" => (offset.y + step).min(px(0.)),
        "pagedown" => (offset.y - step).max(end),
        "home" => px(0.),
        "end" => end,
        _ => return false,
    };
    scroll.set_offset(offset);
    true
}
