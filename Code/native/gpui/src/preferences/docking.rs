//! @brief 화면 배치를 프로젝트와 분리해 미리 정하고 적용 전까지 모든 편집을 초안에 둔다.

mod preview;
#[cfg(test)]
mod tests;

use super::*;
use accessibility::{system_frame, system_label};
use gpui::Stateful;
use crate::scroll_target::Target;
use preview::LayoutRow;

const CONTROL_COUNT: usize = 8;

/// @brief 같은 탭으로 돌아왔을 때 버튼마다 같은 초점 핸들을 유지한다.
pub(super) struct Controls
{
    scroll: ScrollHandle,
    targets: [Target; CONTROL_COUNT],
}

impl Controls
{
    /// @brief 표시 탭의 크기·배치·안내·복원 명령을 실제 표시 순서대로 연결한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<PreferencesView>) -> Self
    {
        let targets = std::array::from_fn(|index|
        {
            let focus = cx.focus_handle().tab_index(4 + index as isize).tab_stop(true);
            Target::new(focus, window, cx)
        });
        Self { scroll: scroll.clone(), targets }
    }

    /// @brief 두 탭이 서로 배타적으로 표시되므로 현재 본문의 첫 번째 설정에만 초점을 둔다.
    pub(super) fn focus_accessibility(&self, window: &mut Window, cx: &mut Context<PreferencesView>)
    {
        let index = usize::from(!cfg!(windows));
        self.targets[index].focus.focus(window, cx);
    }

    /// @brief 창이 작거나 글자가 커진 경우 가려진 명령만 본문 안으로 들인다.
    pub(super) fn track(&self, index: usize, button: Stateful<Div>) -> Div
    {
        let target = &self.targets[index];
        target.track(&self.scroll, button.track_focus(&target.focus))
    }

    /// @brief 마지막 예시에 초점이 오면 뒤따르는 읽기 전용 정보도 같은 스크롤 범위에 포함한다.
    pub(super) fn track_preview(&self, index: usize, sample: Stateful<Div>, details: Div) -> Div
    {
        let target = &self.targets[index];
        let group = div().min_w_0().flex().flex_col().gap(px(3.))
            .child(sample.track_focus(&target.focus))
            .child(details);
        target.track(&self.scroll, group)
    }
}

impl PreferencesView
{
    /// @brief 시안의 표시 탭에서 다른 탭의 키 지정과 색상은 바꾸지 않는다.
    pub(super) fn display_settings(
        &self, factor: f32, colors: Option<SystemColors>, cx: &mut Context<Self>,
    ) -> Div
    {
        let layout = self.draft_layout;
        let keys = self.draft.shortcuts;
        let applied = current(cx).shortcuts;
        let heading = if applied == keys
        {
            "현재 단축키"
        }
        else
        {
            "단축키 변경 미리보기"
        };
        let primary = if layout.shared
        {
            "두 화면 패널 좌우 바꾸기"
        }
        else
        {
            "설계 패널 좌우 바꾸기"
        };
        let summary = if layout.shared
        {
            "두 화면 하단 요약 접기"
        }
        else
        {
            "설계에서 하단 요약 접기"
        };
        let control = |index: usize, id: &'static str, title: &'static str, selected: bool,
                       update: fn(&mut Self), cx: &mut Context<Self>|
        {
            if self.saved.is_none()
            {
                let state = if selected
                {
                    "켬"
                }
                else
                {
                    "끔"
                };
                return div().child(div().id(format!("{id}-value")).child(format!("{title} · {state}")));
            }
            let button = toggle(self.commands.key(id), title, selected, 4 + index as isize, colors)
                .min_h(px(28.)).px_1().py(px(3.));
            self.controls.track(index, self.change(id, button, update, cx))
        };
        let reset = "preferences-layout-reset";
        let reset_button = system_frame(self.commands.key(reset), "배치만 기본값으로", 11, colors, false)
            .min_h(px(28.)).py(px(3.)).child("배치만 기본값으로");
        // @brief 미리보기에는 적용한 키와 초안이 함께 들어갈 폭을 우선 배정한다.
        let switches = div().min_w(px(240.)).flex_1().flex_grow(5.).flex().flex_col().gap(px(3.))
            .child(section_title("작업 공간").text_sm())
            .child(control(1, "preferences-layout-separate", "설계와 결과 따로 배치", !layout.shared,
                |view| view.draft_layout.shared = !view.draft_layout.shared, cx))
            .child(control(2, "preferences-layout-design", primary, layout.design_reversed,
                |view| view.draft_layout.design_reversed = !view.draft_layout.design_reversed, cx))
            .child(control(3, "preferences-summary-design", summary, layout.design_summary_hidden,
                |view| view.draft_layout.design_summary_hidden = !view.draft_layout.design_summary_hidden, cx))
            .when(!layout.shared, |panel| panel
                .child(control(4, "preferences-layout-results", "결과 패널 좌우 바꾸기", layout.results_reversed,
                    |view| view.draft_layout.results_reversed = !view.draft_layout.results_reversed, cx))
                .child(control(5, "preferences-summary-results", "결과에서 하단 요약 접기", layout.results_summary_hidden,
                    |view| view.draft_layout.results_summary_hidden = !view.draft_layout.results_summary_hidden, cx)))
            .child(control(6, "preferences-display-hints", HINTS_LABEL, self.draft.keyboard_hints,
                |view| view.draft.keyboard_hints = !view.draft.keyboard_hints, cx))
            .when(self.saved.is_some(), |panel|
            {
                panel.child(self.controls.track(7, self.change(reset, reset_button,
                    |view| view.draft_layout = DesktopDocking::default(), cx)))
            });
        let info = div().min_w(px(250.)).flex_1().flex_grow(7.).flex().flex_col().gap(px(1.))
            .child(system_label("preferences-layout-scope", format!("미리보기 · {}", preview::scope(layout)), colors))
            .child(LayoutRow::new(layout, false).draw("preferences-preview-design", colors))
            .child(LayoutRow::new(layout, true).draw("preferences-preview-results", colors))
            .child(system_label("preferences-layout-recovery",
                "좁은 창은 탭 또는 세로 배치".to_owned(), colors))
            .child(section_title(heading).text_sm())
            .child(preview::shortcuts(applied, keys, colors));
        div().w_full().min_w_0().flex().flex_col().gap(px(4.))
            .text_sm().line_height(gpui::rems(19. / 16.))
            .child(system_label("preferences-display-policy",
                "사용자 표시 설정입니다. 프로젝트의 단위와 물리 조건은 유지합니다.".to_owned(), colors))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(system_label("preferences-dpi", format!("현재 디스플레이 배율 {:.0}%", 100. * factor), colors))
                .child(control(0, "preferences-large", "앱 글자와 컨트롤 125%", self.draft.larger_controls,
                    |view| view.draft.larger_controls = !view.draft.larger_controls, cx)))
            .child(div().w_full().flex().flex_wrap().gap_2().child(switches).child(info))
    }

    /// @brief 표시 탭의 초안만 갱신하고 원래 값으로 돌아와도 이전 단추를 재사용하지 않는다.
    fn change(
        &self, id: &'static str, button: Stateful<Div>, update: fn(&mut Self), cx: &mut Context<Self>,
    ) -> Stateful<Div>
    {
        self.commands.bind(id, button, cx, move |view, _, cx|
        {
            if view.section == Section::Display && view.saved.is_some()
            {
                view.commands.invalidate();
                update(view);
                view.after_edit();
                cx.notify();
            }
        })
    }
}
