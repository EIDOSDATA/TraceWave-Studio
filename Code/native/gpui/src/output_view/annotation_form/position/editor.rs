//! @brief 좌표를 입력한 자리에서 원래 위치와 미반영 상태, 복구 동작을 제공한다.

use super::*;

impl OutputView
{
    /// @brief 실행 시점에도 같은 치수인지 확인하고 고정·해제·되돌리기 후 원래 입력에 초점을 둔다.
    fn pin_command(&self, action: Edit, cx: &mut Context<Workspace>) -> Div
    {
        let position = &self.annotations.position;
        let selection = position.selection_id;
        let visit = self.visit.id();
        let reviewed = position.reviewed.clone();
        let (target, button) = match action
        {
            Edit::Set => (&position.apply, control("output-pin-set", "위치 고정", 248).aria_label("치수 위치 고정")),
            Edit::Remove => (&position.remove, control("output-pin-remove", "고정 해제", 249).aria_label("선택 치수 고정 해제")),
            Edit::Revert => (&position.revert, control("output-pin-revert", "되돌리기", 250).aria_label("입력 되돌리기")),
        };
        target.track(command(button, cx, move |view, project, cx|
        {
            let position = &view.annotations.position;
            if position.selection_id != selection || position.selected.is_none()
                || view.visit.id() != visit || !view.detail.is_null() || !view.has_review(cx)
            {
                return Ok(None);
            }
            let focus = position.field.handle();
            match action
            {
                Edit::Revert =>
                {
                    if let Some(text) = &reviewed
                    {
                        position.input.update(cx, |input, cx| input.replace_value(text, cx));
                        view.annotations.position.exit_attempted = false;
                    }
                }
                Edit::Set =>
                {
                    let item = view.selected_position().ok_or(Error::Conflict("선택한 치수가 없습니다."))?;
                    if position.point(&item["pin_bounds_mm"], cx).is_err()
                    {
                        return Ok(Some(focus));
                    }
                    view.update_pin(true, project, cx)?;
                }
                Edit::Remove => view.update_pin(false, project, cx)?,
            }
            Ok(Some(focus))
        }))
    }

    /// @brief 좌표와 동작을 나란히 두고 폭이 좁으면 동작만 다음 줄로 내린다.
    /// @details 두 동작의 폭을 확보해 고정 해제와 되돌리기가 바뀌어도 입력 폭을 유지한다.
    pub(super) fn pin_editor(&self, item: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let position = &self.annotations.position;
        let pending = self.pin_pending(cx);
        let buttons = div().id(format!("pin-actions-{}-{}", position.selection_id, self.visit.id()))
            .min_w_0().flex_basis(gpui::rems(10.5))
            .flex().flex_wrap().gap_1().items_center()
            .child(self.pin_command(Edit::Set, cx))
            .when(pending, |row| row.child(self.pin_command(Edit::Revert, cx)))
            .when(!pending && item["pinned"] == true, |row| row.child(self.pin_command(Edit::Remove, cx)));
        let fields = div().w_full().flex().flex_wrap().items_end().gap_2()
            .child(div().min_w_0().flex_basis(px(182.)).flex_grow(1.).child(position.input.clone()))
            .child(buttons);
        let mut editor = div().w_full().min_w_0().flex().flex_col().gap_1().px_2().py_1()
            .border_l_2().border_color(rgb(0x1464ce)).bg(rgb(0xf1f6fc))
            .child(position.heading(item, pending, self.position_beside_paper()))
            .child(fields);
        if pending
        {
            editor = position.with_feedback(editor, item, cx);
        }
        position.field.track_input_section(editor)
    }
}

/// @brief 입력을 취소하는 조작과 기존 고정을 해제하는 조작을 구분한다.
#[derive(Clone, Copy)]
enum Edit
{
    Set,
    Remove,
    Revert,
}
