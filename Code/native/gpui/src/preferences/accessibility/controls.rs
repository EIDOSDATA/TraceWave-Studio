//! @brief 적용 전 초안과 실제 배율을 구분하고 각 설정의 값과 접근성 실행 동작을 연결한다.

use super::*;

impl PreferencesView
{
    /// @brief 화면 탭과 색상 탭에서 동일한 초안 및 설정 창의 초점 스크롤을 재사용한다.
    pub(super) fn accessibility_options(
        &self, factor: f32, colors: Option<SystemColors>, cx: &mut Context<Self>,
    ) -> Div
    {
        let option = |index: usize, id: &'static str, caption: &'static str, checked: bool,
                      change: fn(&mut DesktopPreferences), cx: &mut Context<Self>|
        {
            if self.saved.is_none()
            {
                let state = if checked {"켬"} else {"끔"};
                return div().id(format!("{id}-value")).child(format!("{caption} · {state}")).into_any_element();
            }
            let button = toggle(self.commands.key(id), caption, checked, 4 + index as isize, colors);
            let button = self.commands.bind(id, button, cx, move |view, _, cx|
            {
                if view.section == Section::Accessibility
                {
                    view.edit(change, cx);
                }
            });
            self.controls.track(index, button).into_any_element()
        };
        let scale = |larger: bool|
        {
            if larger
            {
                "125%"
            }
            else
            {
                "100%"
            }
        };
        let current = scale(super::super::current(cx).larger_controls);
        let draft = scale(self.draft.larger_controls);
        let size = if current == draft
        {
            format!("앱 배율 {current}")
        }
        else
        {
            format!("현재 앱 {current} · 초안 {draft}")
        };
        div().flex_1().min_w(px(258.)).flex().flex_col().gap_1()
            .child(section_title("색상과 접근성").text_sm())
            .when(cfg!(windows), |list|
            {
                list.child(option(0, "preferences-windows-contrast", "Windows 대비 따르기",
                    !self.draft.use_studio_colors, |draft| draft.use_studio_colors = !draft.use_studio_colors, cx))
            })
            .child(system_label("preferences-accessibility-dpi",
                format!("현재 디스플레이 배율 {:.0}%", 100. * factor), colors))
            .child(option(1, "preferences-accessibility-scale", "앱 글자와 컨트롤 125%",
                self.draft.larger_controls, |draft| draft.larger_controls = !draft.larger_controls, cx))
            .child(system_label("preferences-preview-scale", size, colors))
            .child(option(2, "preferences-status-symbols", "상태 기호 함께 표시",
                !self.draft.hide_status_symbols, |draft| draft.hide_status_symbols = !draft.hide_status_symbols, cx))
            .child(option(3, "preferences-focus", "입력 초점 테두리 강조",
                self.draft.strong_input_focus, |draft| draft.strong_input_focus = !draft.strong_input_focus, cx))
            .child(system_label("preferences-preview-symbols", if self.draft.hide_status_symbols
            {
                "기호를 숨겨도 이름은 보입니다.".to_owned()
            }
            else
            {
                "상태 기호를 표시합니다.".to_owned()
            }, colors))
    }
}
