//! @brief 선택한 참조 치수의 실제 종이 좌표를 입력하고 같은 벡터를 갱신한다.

use super::*;

/// @brief 선택한 치수와 편집 중인 종이 좌표를 분리한다.
pub(super) struct Position
{
    selected: Option<(String,String)>,
    input: Entity<Note>,
    offset: usize,
}

impl Position
{
    /// @brief 종이 위치 입력에 고정된 탭 순서를 준다.
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {selected:None,input:cx.new(|cx| Note::new("output-pin-point","종이 고정 좌표 (mm) · X, Y",cx).with_tab_index(247)),offset:0}
    }

    /// @brief 원본이 바뀌면 이전 원본의 선택을 해제한다.
    pub(super) fn reset(&mut self)
    {
        self.selected = None;
        self.offset = 0;
    }

    /// @brief 검토에 포함된 치수의 실제 종이 좌표를 읽는다.
    fn select(&mut self, item: &Value, cx: &mut App)
    {
        self.selected = item_identity(item);
        let text = format!("{}, {}",item["point_mm"][0],item["point_mm"][1]);
        self.input.update(cx,|input,cx| input.replace_value(&text,cx));
    }

    /// @brief 확정한 유한 좌표가 실제 종이의 허용 범위에 속하는지 확인한다.
    fn point(&self, limits: &Value, cx: &App) -> Result<[f64;2]>
    {
        let text = self.input.read(cx).committed_value().ok_or(Error::Schema("조합 중인 종이 좌표를 먼저 확정하십시오."))?;
        let (x,y) = text.split_once(',').ok_or(Error::Schema("종이 X, Y를 쉼표로 구분하여 입력하십시오."))?;
        let coordinate = |value: &str| value.trim().parse::<f64>().ok().filter(|value| value.is_finite())
            .ok_or(Error::Schema("종이 좌표에는 유한한 밀리미터 숫자가 필요합니다."));
        let point = [coordinate(x)?,coordinate(y)?];
        let mut edges = rows(limits).iter().filter_map(Value::as_f64);
        let [left,bottom,right,top] = [();4].map(|()| edges.next().unwrap_or(f64::NAN));
        if !(left..=right).contains(&point[0]) || !(bottom..=top).contains(&point[1])
        {
            return Err(Error::Schema("치수 문자가 도면 영역 안에 들어오는 종이 좌표를 입력하십시오."));
        }
        Ok(point)
    }
}

impl OutputView
{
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
    fn update_pin(&mut self, fixed: bool, project: &Project, cx: &App) -> Result<()>
    {
        if !self.has_review(cx)
        {
            return Err(Error::Conflict("현재 조건으로 출력 내용을 다시 검토하십시오."));
        }
        let item = self.selected_position().ok_or(Error::Schema("먼저 종이 좌표를 정할 치수를 선택하십시오."))?;
        let view = self.annotations.recipe["view"]["layer_id"].as_str().unwrap_or("outline").to_owned();
        let (source,key) = item_identity(item).ok_or(Error::Integrity("치수 위치의 원래 ID가 없습니다."))?;
        let point = fixed.then(|| self.annotations.position.point(&item["pin_bounds_mm"],cx)).transpose()?;
        let mut recipe = self.preview["options"]["annotations"].clone();
        let pins = recipe["placement"]["pins"].as_array_mut().ok_or(Error::Integrity("검토한 도면의 고정 위치가 없습니다."))?;
        pins.retain(|pin| pin["view_id"] != view || pin["source_id"] != source || pin["key"] != key);
        if let Some(point) = point
        {
            if pins.len() >= 256
            {
                return Err(Error::Resource("수동 고정 위치는 최대 256개입니다."));
            }
            pins.push(json!({"view_id":view,"source_id":source,"key":key,"point_mm":point}));
        }
        let source = self.snapshot.as_ref().ok_or(Error::Conflict("봉인 원본을 다시 선택하십시오."))?;
        let mut options = self.options.clone();
        options["annotations"] = recipe.clone();
        let preview = project.preview_output_drawing(source, self.format, &options)?;
        let pages = rows(&preview["pages"]);
        self.page = position_page(pages).unwrap_or(0);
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
                .child(control("output-pin-paper","고정한 위치의 용지 적용",235).on_click(action(cx,|view,_,cx|
                {
                    let paper = view.annotations.recipe["placement"]["paper"].clone();
                    view.apply_annotation_paper(&paper,cx);
                    Ok(())
                })))
                .child(control("output-pins-reset","초안의 위치 고정 모두 해제",236).on_click(action(cx,|view,_,_|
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
            let title = item["title"].as_str().unwrap_or("치수");
            let mode = if item["pinned"] == true {"고정"} else {"자동"};
            let chosen = item_identity(item).is_some_and(|item| self.annotations.position.selected.as_ref() == Some(&item));
            let item = item.clone();
            choices = choices.child(choice(format!("output-pin-choice-{index}"),format!("{title} 종이 위치 · {mode}"),
                chosen,237+index as isize).on_click(action(cx,move |view,_,cx|
                {
                    view.annotations.position.select(&item, cx);
                    if let Some(page) = position_page(rows(&view.preview["pages"]))
                        && view.page != page
                    {
                        view.page = page;
                        view.viewport = viewport::Viewport::default();
                    }
                    Ok(())
                })));
        }
        result = result.child(choices);
        if items.len() > PER_PAGE
        {
            result = result.child(nav(cx,start,items.len(),("output-pin-back","이전 치수 위치","output-pin-more","다음 치수 위치",245),
                |form,page| form.position.offset = page));
        }
        if let Some(item) = self.selected_position()
        {
            result = result.child(div().flex().flex_wrap().items_center().gap_1()
                .child(div().flex_1().min_w(px(140.)).child(self.annotations.position.input.clone()))
                .child(control("output-pin-set","치수 위치 고정",248)
                    .on_click(action(cx,|view,project,cx| view.update_pin(true,project,cx))))
                .when(item["pinned"] == true,|row| row.child(control("output-pin-remove","선택 치수 고정 해제",249)
                    .on_click(action(cx,|view,project,cx| view.update_pin(false,project,cx))))));
        }
        result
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
