//! @brief 좌표를 입력한 자리에서 원래 위치와 미반영 상태, 복구 동작을 제공한다.

use super::*;

impl OutputView
{
    /// @brief 실행 시점에도 같은 치수인지 확인하고 고정·해제·되돌리기 후 원래 입력에 초점을 둔다.
    fn pin_command(&self, action: Edit, cx: &mut Context<Workspace>) -> Div
    {
        let position = &self.annotations.position;
        let selected = position.selected.clone();
        let reviewed = position.reviewed.clone();
        let (target, button) = match action
        {
            Edit::Set => (&position.apply, control("output-pin-set", "치수 위치 고정", 248)),
            Edit::Remove => (&position.remove, control("output-pin-remove", "선택 치수 고정 해제", 249)),
            Edit::Revert => (&position.revert, control("output-pin-revert", "입력 되돌리기", 250)),
        };
        target.track(command(button, cx, move |view, project, cx|
        {
            let position = &view.annotations.position;
            if position.selected != selected || position.reviewed != reviewed || !view.has_review(cx)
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

    /// @brief 입력 오류와 아직 고정하지 않은 정상 좌표를 다른 문구로 알린다.
    pub(super) fn pin_editor(&self, item: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let position = &self.annotations.position;
        let pending = self.pin_pending(cx);
        let name = item["title"].as_str().unwrap_or("치수").replace(" / ", " · ");
        let mode = if item["pinned"] == true
        {
            "고정"
        }
        else
        {
            "자동"
        };
        let point = position.reviewed.as_deref().unwrap_or_default();
        let caption = format!("{name} · 검토 위치 ({point}) mm · {mode}");
        let mut editor = div().w_full().min_w_0().flex().flex_col().gap_1().p_2()
            .border_l_2().border_color(rgb(0x1464ce)).bg(rgb(0xf1f6fc))
            .child(label("output-pin-reviewed", caption));
        if pending
        {
            if position.exit_attempted
            {
                editor = editor.child(alert("output-pin-exit",
                    "입력한 좌표가 남아 있습니다. 고정하거나 되돌린 뒤 다시 닫거나 이동하세요.".to_owned())
                    .text_color(rgb(0x794500)));
            }
            editor = match position.point(&item["pin_bounds_mm"], cx)
            {
                Ok(_) => editor.child(label("output-pin-draft",
                    "미반영 · 위치를 고정하면 도면에 표시됩니다.".to_owned()).text_color(rgb(0x794500))),
                Err(error) =>
                {
                    let message = match error
                    {
                        Error::Schema(reason) => reason.to_string(),
                        _ => error.to_string(),
                    };
                    editor.child(alert("output-pin-invalid", message)
                        .text_color(rgb(0x91251e)).bg(rgb(0xffefed)).p_1())
                }
            };
        }
        let buttons = div().flex().flex_wrap().gap_1().items_center()
            .child(self.pin_command(Edit::Set, cx))
            .when(pending, |row| row.child(self.pin_command(Edit::Revert, cx)))
            .when(!pending && item["pinned"] == true, |row| row.child(self.pin_command(Edit::Remove, cx)));
        position.field.track_input_section(editor.child(position.input.clone()).child(buttons))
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
