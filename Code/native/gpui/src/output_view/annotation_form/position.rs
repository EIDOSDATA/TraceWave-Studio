//! @brief 선택한 참조 치수의 실제 종이 좌표를 입력하고 같은 벡터를 갱신한다.

mod draft;
mod editor;
mod layout;

use super::*;

/// @brief 선택한 치수와 편집 중인 종이 좌표를 분리한다.
pub(super) struct Position
{
    selection_id: Uuid,
    selected: Option<(String, String)>,
    reviewed: Option<String>,
    exit_attempted: bool,
    input: Entity<Note>,
    offset: usize,
    choices: [FocusTarget; PER_PAGE],
    field: FocusTarget,
    apply: FocusTarget,
    remove: FocusTarget,
    revert: FocusTarget,
    _watch: Subscription,
}

impl Position
{
    /// @brief 입력이 바뀌면 같은 프레임에서 게시와 개정 적용 상태를 다시 계산한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let input = cx.new(|cx| Note::new("output-pin-point", "종이 고정 좌표 (mm) · X, Y", cx).with_tab_index(247));
        let field = FocusTarget::for_input(input.read(cx).focus.clone(), window, cx);
        let watch = cx.observe(&input, |workspace, _, cx|
        {
            let scroll = workspace.scroll.clone();
            workspace.edit_output(|view, _| view.annotations.position.field.reveal_after_layout(&scroll));
            cx.notify();
        });
        Self
        {
            selection_id: Uuid::new_v4(),
            selected: None,
            reviewed: None,
            exit_attempted: false,
            input,
            offset: 0,
            choices: std::array::from_fn(|index| FocusTarget::new(237 + index as isize, window, cx)),
            field,
            apply: FocusTarget::new(248, window, cx),
            remove: FocusTarget::new(249, window, cx),
            revert: FocusTarget::new(250, window, cx),
            _watch: watch,
        }
    }

    /// @brief 원본이나 도면 조건이 바뀌면 이전 검토의 좌표를 사용하지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.selected = None;
        self.reviewed = None;
        self.exit_attempted = false;
        self.offset = 0;
    }

    /// @brief 선택과 고정·해제 직후 실제 도면에 표시한 좌표를 복원 기준으로 삼는다.
    fn select(&mut self, item: &Value, cx: &mut App) -> Result<()>
    {
        let key = item_identity(item).ok_or(Error::Integrity("치수 위치의 원래 ID가 없습니다."))?;
        let text = draft::coordinates(item)?;
        self.input.update(cx, |input, cx| input.replace_value(&text, cx));
        // 같은 치수로 돌아와도 이전 편집의 단추로 현재 좌표를 바꿀 수 없다.
        self.selection_id = Uuid::new_v4();
        self.selected = Some(key);
        self.reviewed = Some(text);
        self.exit_attempted = false;
        Ok(())
    }

    /// @brief 조합 중인 글자는 확정값으로 해석하지 않는다.
    fn point(&self, limits: &Value, cx: &App) -> Result<[f64; 2]>
    {
        draft::point(self.input.read(cx).committed_value(), limits)
    }
}

impl OutputView
{
    /// @brief 치수 입력과 마지막 검토가 다른 동안은 이전 위치로 게시하지 않는다.
    pub(in crate::output_view) fn pin_pending(&self, cx: &App) -> bool
    {
        let position = &self.annotations.position;
        draft::pending(position.reviewed.as_deref(), position.input.read(cx).committed_value())
    }

    /// @brief 조건 변경을 보류하면 원래 치수의 편집 위치를 다시 표시한다.
    pub(in crate::output_view) fn pending_pin_focus(&mut self, cx: &App) -> Option<FocusHandle>
    {
        if !self.pin_pending(cx)
        {
            return None;
        }
        self.detail = Value::Null;
        self.details_open = false;
        self.annotations.open = true;
        Some(self.annotations.position.field.handle())
    }

    /// @brief 다른 작업을 보다가 닫아도 원래 입력으로 돌아와 고정 또는 취소를 선택하게 한다.
    pub(crate) fn pin_exit_focus(&mut self, scroll: &ScrollHandle, cx: &App) -> Option<FocusHandle>
    {
        let focus = self.pending_pin_focus(cx)?;
        self.annotations.position.exit_attempted = true;
        self.annotations.position.field.reveal_after_layout(scroll);
        Some(focus)
    }

    /// @brief 검토를 폐기할 때 이전 치수의 기준 좌표를 같이 해제한다.
    pub(in crate::output_view) fn reset_position(&mut self)
    {
        self.annotations.position.reset();
    }

    /// @brief 해당 도면의 위치 목록을 원문 순서대로 가져온다.
    fn position_items(&self) -> &[Value]
    {
        let pages = rows(&self.preview["pages"]);
        position_page(pages).map(|index| rows(&pages[index]["dimension_placements"]["items"])).unwrap_or_default()
    }

    /// @brief 표 위치가 달라져도 같은 참조 치수를 찾는다.
    fn selected_position(&self) -> Option<&Value>
    {
        let selected = self.annotations.position.selected.as_ref()?;
        self.position_items().iter().find(|item| item_identity(item).as_ref() == Some(selected))
    }

    /// @brief 새 위치 검토에 실패하면 기존 검토와 배치 처방을 그대로 보존한다.
    fn update_pin(&mut self, fixed: bool, project: &Project, cx: &mut App) -> Result<()>
    {
        if !self.has_review(cx)
        {
            return Err(Error::Conflict("현재 조건으로 출력 내용을 다시 검토하십시오."));
        }
        if !fixed
        {
            self.require_pin_decision(cx)?;
        }
        let item = self.selected_position().ok_or(Error::Schema("먼저 종이 좌표를 정할 치수를 선택하십시오."))?;
        let view = self.annotations.recipe["view"]["layer_id"].as_str().unwrap_or("outline").to_owned();
        let (source_id, key) = item_identity(item).ok_or(Error::Integrity("치수 위치의 원래 ID가 없습니다."))?;
        let point = fixed.then(|| self.annotations.position.point(&item["pin_bounds_mm"],cx)).transpose()?;
        let mut recipe = self.preview["options"]["annotations"].clone();
        let pins = recipe["placement"]["pins"].as_array_mut().ok_or(Error::Integrity("검토한 도면의 고정 위치가 없습니다."))?;
        pins.retain(|pin| pin["view_id"] != view || pin["source_id"] != source_id || pin["key"] != key);
        if let Some(point) = point
        {
            if pins.len() >= 256
            {
                return Err(Error::Resource("수동 고정 위치는 최대 256개입니다."));
            }
            pins.push(json!({"view_id":view,"source_id":source_id,"key":key,"point_mm":point}));
        }
        let source = self.snapshot.as_ref().ok_or(Error::Conflict("봉인 원본을 다시 선택하십시오."))?;
        let mut options = self.options.clone();
        options["annotations"] = recipe.clone();
        let preview = project.preview_output_drawing(source, self.format, &options)?;
        let pages = rows(&preview["pages"]);
        let page = position_page(pages).ok_or(Error::Integrity("갱신한 도면에 치수 위치가 없습니다."))?;
        let updated = rows(&pages[page]["dimension_placements"]["items"]).iter().find(|item|
        {
            item["source_id"] == source_id && item["key"] == key
        }).ok_or(Error::Integrity("갱신한 도면에 선택한 치수가 없습니다."))?;
        self.annotations.position.select(updated, cx)?;
        self.page = page;
        self.annotations.recipe = recipe;
        self.preview = preview;
        Ok(())
    }

    /// @brief 고정 위치와 충돌을 구분하고 실제 치수별 좌표를 편집한다.
    pub(super) fn render_position(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut result = div().flex().flex_col().gap_1();
        let layout = &self.annotations.recipe["placement"];
        if !rows(&layout["pins"]).is_empty()
        {
            result = result.child(div().flex().flex_wrap().gap_1()
                .child(control("output-pin-paper","고정한 위치의 용지 적용",235).on_click(drawing_change(cx,|view,_,cx|
                {
                    let paper = view.annotations.recipe["placement"]["paper"].clone();
                    view.apply_annotation_paper(&paper,cx);
                    Ok(())
                })))
                .child(control("output-pins-reset","초안의 위치 고정 모두 해제",236).on_click(drawing_change(cx,|view,_,_|
                {
                    view.annotations.recipe["placement"]["pins"] = json!([]);
                    view.invalidate();
                    Ok(())
                }))));
        }
        let items = self.position_items();
        let review = &self.preview["annotation_review"];
        if review.is_null() || !self.has_review(cx)
        {
            return result;
        }
        for (index,row) in rows(&review["missing"]).iter().enumerate()
        {
            result = result.child(alert(format!("output-annotation-missing-{index}"),
                format!("{} · {}",row["title"].as_str().unwrap_or_default(),row["reason"].as_str().unwrap_or_default())));
        }
        let report = &review["placement"];
        let last = items.len().saturating_sub(1) / PER_PAGE * PER_PAGE;
        let start = self.annotations.position.offset.min(last);
        result = result.child(section_title("종이 위치"))
            .child(label("output-placement-status",format!("자동 이동 {}개 · 고정 {}개 · 충돌 {}개 · 배치 불가 {}개",
                report["moved"],report["pinned"],rows(&report["collisions"]).len(),rows(&report["unavailable"]).len())));
        for (index,row) in rows(&report["collisions"]).iter().enumerate()
        {
            result = result.child(alert(format!("output-placement-conflict-{index}"),
                format!("치수 충돌 · {}",row["title"].as_str().unwrap_or_default())));
        }
        for (index,row) in rows(&report["unavailable"]).iter().enumerate()
        {
            result = result.child(alert(format!("output-placement-unavailable-{index}"),
                format!("{} · {}",row["key"].as_str().unwrap_or_default(),row["reason"].as_str().unwrap_or_default())));
        }
        let mut choices = div().flex().flex_wrap().gap_1();
        for (index,item) in items.iter().skip(start).take(PER_PAGE).enumerate()
        {
            let title = item["title"].as_str().unwrap_or("치수").replace(" / ", " · ");
            let mode = if item["pinned"] == true
            {
                "고정"
            }
            else
            {
                "자동"
            };
            let key = item_identity(item);
            let chosen = key.is_some() && self.annotations.position.selected == key;
            let button = choice(format!("output-pin-choice-{index}"), format!("{title} 종이 위치 · {mode}"),
                chosen, 237 + index as isize);
            let button = command(button, cx, move |view, _, cx|
            {
                if let Some(focus) = view.pending_pin_focus(cx)
                {
                    return Ok(Some(focus));
                }
                let item = view.position_items().get(start + index)
                    .filter(|item| item_identity(item) == key)
                    .ok_or(Error::Conflict("검토한 치수 목록이 바뀌었습니다."))?.clone();
                view.annotations.position.select(&item, cx)?;
                if let Some(page) = position_page(rows(&view.preview["pages"])) && view.page != page
                {
                    view.page = page;
                    view.viewport = viewport::Viewport::default();
                }
                Ok(Some(view.annotations.position.field.handle()))
            });
            choices = choices.child(self.annotations.position.choices[index].track(button));
        }
        result = result.child(choices);
        if items.len() > PER_PAGE
        {
            result = result.child(nav(cx,start,items.len(),("output-pin-back","이전 치수 위치","output-pin-more","다음 치수 위치",245),
                |form,page| form.position.offset = page));
        }
        if !self.position_beside_paper() && let Some(item) = self.selected_position()
        {
            result = result.child(self.pin_editor(item, cx));
        }
        result
    }

    /// @brief 짧은 창에서 입력과 도면을 나란히 놓아도 동일한 좌표 입력기만 한 번 노출한다.
    pub(in crate::output_view) fn position_editor(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        if !self.annotations.open || !self.annotations.enabled || !self.has_review(cx)
        {
            return None;
        }
        Some(self.pin_editor(self.selected_position()?, cx))
    }
}

/// @brief 홀 표나 외형에 빈 배치 항목이 있더라도 실제 좌표가 있는 도면을 찾는다.
fn position_page(pages: &[Value]) -> Option<usize>
{
    pages.iter().position(|page| !rows(&page["dimension_placements"]["items"]).is_empty())
}

/// @brief 같은 참조에서 파생된 서로 다른 치수 키를 구분한다.
fn item_identity(item: &Value) -> Option<(String,String)>
{
    Some((item["source_id"].as_str()?.to_owned(),item["key"].as_str()?.to_owned()))
}

#[cfg(test)]
mod tests
{
    use super::{json, position_page};

    /// @brief 출력 뷰 순서를 바꿔도 처음의 빈 배치와 홀 표를 건너뛴다.
    #[test]
    fn find_the_page_that_actually_contains_placements()
    {
        let mut pages = [json!({"dimension_placements":null}), json!({"dimension_placements":{"items":[]}}),
            json!({"dimension_placements":{"items":[{"key":"board.x"}]}})];
        assert_eq!(position_page(&pages), Some(2));
        pages.swap(2, 0);
        assert_eq!(position_page(&pages), Some(0));
        assert_eq!(position_page(&pages[1..]), None);
    }
}
