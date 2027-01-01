//! @brief 기대 연결의 양쪽 도체를 검색하고 편집하던 쪽으로 돌아간다.

use super::{Draft, SIDES, Workspace, control, label, navigation_control, rows, section_title, text};
use gpui::{Context, Div, Role, Window, div, prelude::*};
use uuid::Uuid;

pub(super) const CHOICES_VISIBLE: usize = 12;

impl Draft
{
    /// @brief 이름과 ID 검색 결과에 현재 선택과 반대편 대상의 사용 여부를 함께 표시한다.
    pub(super) fn render_picker(&self, side: usize, request: Uuid, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let objects = rows(&self.choices["objects"]);
        let matches = objects.iter().filter(|row| !text(&row["value"]).is_empty() &&
            (text(&row["label"]).to_lowercase().contains(&query) || text(&row["value"]).to_lowercase().contains(&query)));
        let count = matches.clone().count();
        let displayed = count.min(CHOICES_VISIBLE);
        div().id(format!("connection-picker-{request}")).w_full().flex().flex_col().gap_2().child(section_title(format!("{} 선택", SIDES[side])))
            .child(div().flex().child(control("connection-draft-object-back", "편집으로 돌아가기", 65)
                .on_click(cx.listener(move |view, _, window, cx| view.close_connection_picker(request, window, cx)))))
            .child(self.query.clone())
            .child(div().flex().child(control("connection-draft-object-none", "미정으로 두기", 74)
                .on_click(cx.listener(move |view, _, window, cx| view.set_connection_object(request, "", window, cx)))))
            .child(label("connection-draft-objects-count", format!("도체 {displayed}개 표시 · 총 {count}개")))
            .when(count > CHOICES_VISIBLE, |panel| panel.child(label("connection-draft-object-narrow",
                "더 많은 글자나 도체 ID를 입력해 목록을 좁히십시오.".to_owned())))
            .child(div().id("connection-draft-objects").accessibility_id("connection-draft-objects").role(Role::Group)
                .aria_label("선택할 도체").flex().flex_wrap().gap_2().children(matches.take(CHOICES_VISIBLE).enumerate().map(|(index, row)|
                {
                    let id = text(&row["value"]).to_owned();
                    let name = text(&row["label"]).to_owned();
                    let active = self.pair.ids[side] == id;
                    let (visible, spoken) = self.pair.candidate(side, &id, &name);
                    let choice = navigation_control(format!("connection-draft-object-{id}"), &visible, 75 + index as isize, active)
                        .aria_label(spoken)
                        .on_click(cx.listener(move |view, _, window, cx| view.set_connection_object(request, &id, window, cx)));
                    self.candidates[index].track(choice)
                })))
    }

    /// @brief 매번 전체 후보로 시작하도록 이전 검색어를 지운다.
    pub(in crate::workspace::target_band::connections) fn pick_side(&mut self, side: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.pick = Some((side, Uuid::new_v4()));
        self.query.update(cx, |query, cx| query.replace_value("", cx));
        self.query.read(cx).focus.clone().focus(window, cx);
    }

    /// @brief 같은 쪽을 다시 열어도 이전 선택창의 미정·선택·복귀 요청을 받지 않는다.
    pub(in crate::workspace::target_band::connections) fn accepts_picker(&self, request: Uuid) -> bool
    {
        self.pick.is_some_and(|(_, current)| current == request)
    }

    /// @brief 후보를 고르지 않고 돌아와도 원래 쪽으로 초점을 보낸다.
    pub(in crate::workspace::target_band::connections) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some((side, _)) = self.pick.take()
        {
            self.side_focus[side].focus(window, cx);
        }
    }

    /// @brief 고른 도체를 초안에만 반영하고 선택 목록을 닫는다.
    pub(in crate::workspace::target_band::connections) fn set_object(&mut self, id: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some((side, _)) = self.pick
        {
            self.pair.select(side, id);
        }
        self.close_picker(window, cx);
    }
}
