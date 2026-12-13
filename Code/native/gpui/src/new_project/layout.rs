//! @brief 시작 작업을 잠시 분리하고 새 프로젝트의 입력, 검토와 생성을 한 창 안에서 제공한다.

use super::*;
use crate::workspace::control_frame_base;
use gpui::KeyDownEvent;

const BLUE: u32 = 0x1464ce;
const EDGE: u32 = 0xd5deea;

/// @brief 표시 단위의 기호와 읽는 이름을 분리하고 파일과 접근성 ID에는 저장 기호를 쓴다.
fn unit_caption(unit: LengthDisplayUnit) -> (&'static str, &'static str)
{
    match unit
    {
        LengthDisplayUnit::Millimeter => ("mm", "밀리미터"),
        LengthDisplayUnit::Micrometer => ("µm", "마이크로미터"),
        LengthDisplayUnit::Meter => ("m", "미터"),
    }
}

impl NewProject
{
    /// @brief 배경 명령과 분리한 양식에서 이름·위치·단위를 입력한 뒤 한 번만 접수한다.
    pub(crate) fn render(&self, picking: bool, error: Option<&str>, cx: &mut Context<Studio>) -> Div
    {
        let dialog = div().id("startup-new-project").accessibility_id("startup-new-project")
            .role(Role::Dialog).aria_label("새 프로젝트")
            .w_full().max_w(px(866.)).min_h_0().flex_1().max_h(px(644.)).flex().flex_col()
            .bg(rgb(0xffffff)).text_sm().text_color(rgb(0x20344c))
            .border_1().border_color(rgb(EDGE))
            .on_key_down(cx.listener(|studio, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && !event.is_held
                    && studio.new_project.as_ref().is_some_and(|draft| !draft.composing(cx))
                {
                    cx.stop_propagation();
                    studio.cancel_new_project(window, cx);
                }
            }))
            .child(div().flex().flex_none().items_center().justify_between().bg(rgb(0xf1f5fb))
                .border_b_1().border_color(rgb(EDGE)).p_2()
                .child(crate::workspace::section_title("새 프로젝트"))
                .when(!self.publishing, |title|
                {
                    title.child(control("new-project-close", "닫기", 13)
                        .on_click(cx.listener(|studio, _, window, cx| studio.cancel_new_project(window, cx))))
                }));
        if self.publishing
        {
            return div().min_h_0().w_full().flex_1().flex().flex_col().items_center().justify_center()
                .child(dialog.child(div().id("creating-project").accessibility_id("creating-project")
                    .role(Role::Status).aria_label("빈 프로젝트 저장 중").p_3().child("빈 프로젝트 저장 중")));
        }
        let parent = self.parent.as_ref().map_or_else(|| "저장 위치를 선택하십시오.".to_owned(),
            |path| format!("저장 위치 · {}", crate::recent_projects::display_path(path)));
        let preview = location::preview(self.parent.as_deref(), self.name.read(cx).committed_value(),
            self.folder_name.read(cx).committed_value());
        let body = div().id("new-project-fields").accessibility_id("new-project-fields")
            .role(Role::Group).aria_label("프로젝트 이름과 저장 위치")
            .min_h_0().flex_1().flex().flex_col().gap_3().p_3().overflow_y_scroll().track_scroll(&self.scroll)
            .child(div().flex_none().child(self.name.clone()))
            .child(div().flex_none().flex().flex_wrap().items_center().gap_2()
                .child(label("new-project-parent", parent).flex_1().min_w(px(186.)))
                .child(control("new-project-choose-parent", "폴더 선택", 6).track_focus(&self.folder_button)
                    .on_click(cx.listener(Studio::choose_project))))
            .child(div().flex_none().flex().flex_col().gap_1().child(self.folder_name.clone())
                .child(label("new-project-preview", preview)))
            .child(self.units(cx))
            .child(label("new-project-unset",
                "주파수와 물성은 자동으로 채우지 않습니다. 생성 후 설계 목표와 기판, 형상을 입력하세요.".to_owned())
                .flex_none().p_2().bg(rgb(0xeaf3ff)));
        let pane = dialog.child(body)
            .when(picking, |pane| pane.child(div().id("project-picker-status").accessibility_id("project-picker-status")
                .role(Role::Status).aria_label("폴더 선택 중").child("폴더 선택 중")))
            .when_some(error, |pane, error|
            {
                pane.child(div().id("note-error").accessibility_id("note-error").role(Role::Alert)
                    .flex_none()
                    .aria_label(error.to_owned()).bg(rgb(0xffefed)).text_color(rgb(0x9c251f)).p_2().child(error.to_owned()))
            })
            .child(self.actions(cx));
        div().min_h_0().w_full().flex_1().flex().flex_col().items_center().justify_center().child(pane)
    }

    /// @brief 선택한 표시 단위와 시작 방식을 명시하고 물리량의 미정 상태는 그대로 둔다.
    fn units(&self, cx: &mut Context<Studio>) -> Div
    {
        let group = div().id("new-project-length-unit").accessibility_id("new-project-length-unit").role(Role::Group)
            .aria_label("표시 길이 단위").flex().flex_wrap().items_center().gap_2().child("표시 길이 단위")
            .children(LengthDisplayUnit::CHOICES.into_iter().enumerate().map(|(index, unit)|
            {
                let id = unit.symbol();
                let (symbol, title) = unit_caption(unit);
                let selected = self.length_unit == unit;
                named_control(format!("new-project-unit-{id}"), symbol, 8 + index as isize)
                    .track_focus(&self.unit_focus[index])
                    .aria_label(format!("{title} ({symbol})")).aria_selected(selected)
                    .when(selected, |button| button.bg(rgb(0xe3f0ff)).border_color(rgb(BLUE))
                        .aria_label(format!("{title} ({symbol}) · 선택됨")).underline())
                    .on_click(cx.listener(move |studio, _, window, cx|
                    {
                        if let Some(draft) = &mut studio.new_project
                            && !draft.publishing && !studio.choosing_project
                        {
                            draft.length_unit = unit;
                            draft.unit_focus[index].focus(window, cx);
                            cx.notify();
                        }
                    }))
            }));
        div().flex_none().flex().flex_wrap().items_center().gap_3()
            .child(group)
            .child(label("new-project-mode", "시작 방식 · 빈 설계".to_owned()))
    }

    /// @brief 확인과 취소는 스크롤 아래에 고정한다.
    fn actions(&self, cx: &mut Context<Studio>) -> Div
    {
        div().flex_none().flex().flex_wrap().gap_2().items_center().justify_end().p_3()
            .border_t_1().border_color(rgb(EDGE))
            .child(label("new-project-summary", format!("빈 설계 · 표시 단위 {}", unit_caption(self.length_unit).0))
                .flex_1().min_w(px(150.)))
            .child(control("cancel-new-project", "취소", 11)
                .on_click(cx.listener(|studio, _, window, cx| studio.cancel_new_project(window, cx))))
            .child(control_frame_base("create-new-project", "프로젝트 만들기", 12)
                .bg(rgb(BLUE)).text_color(rgb(0xffffff)).border_2().border_color(rgb(BLUE))
                .hover(|style| style.bg(rgb(0x1157b3))).focus(|style| style.border_color(rgb(0x0b2545)).underline())
                .child("프로젝트 만들기").on_click(cx.listener(Studio::create_new_project)))
    }
}
