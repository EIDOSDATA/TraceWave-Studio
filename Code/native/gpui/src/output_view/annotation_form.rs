//! @brief 봉인 도면의 참조 치수와 고정 위치를 키보드로 편집한다.

mod position;

use super::*;

const PLACEMENT_PROFILE: &str = "rfad.drawing-placement/0.1";
const CATEGORIES: &[(&str,&str)] = &[("board","기판 외곽"),("holes","홀 중심"),("arcs","원호 반경"),("feeds","급전 간극")];
const STYLES: &[(&str,&str)] = &[("baseline","기준선식"),("chain","연쇄식"),("ordinate","좌표식")];
const PER_PAGE: usize = 8;

pub(super) struct Form
{
    open: bool,
    enabled: bool,
    expected: Option<Uuid>,
    recipe: Value,
    datum_page: usize,
    model_page: usize,
    position: position::Position,
}

impl Form
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self {open:false,enabled:false,expected:None,recipe:Value::Null,datum_page:0,model_page:0,position:position::Position::new(window, cx)}
    }

    pub(super) fn is_open(&self) -> bool
    {
        self.open
    }

    pub(super) fn toggle(&mut self)
    {
        self.open = !self.open;
    }

    pub(super) fn reset_selection(&mut self)
    {
        self.datum_page = 0;
        self.model_page = 0;
        self.position.reset();
    }

    /// @brief 선택한 종이에서만 고정 위치를 사용하고 저장한 설정을 수정하지 않는다.
    pub(super) fn build_recipe(&self, options: &Value) -> Result<Option<Value>>
    {
        if !self.enabled
        {
            return Ok(None);
        }
        let paper = paper_settings(options);
        let mut recipe = self.recipe.clone();
        let selected = &recipe["placement"]["paper"];
        let pins = rows(&recipe["placement"]["pins"]);
        let matches = same_paper(&paper,selected);
        if !pins.is_empty() && !matches
        {
            return Err(Error::Schema("고정 위치의 용지·방향·축척을 적용하거나 이 초안의 고정을 해제하십시오."));
        }
        if !matches
        {
            recipe["placement"] = json!({"profile":PLACEMENT_PROFILE,"paper":paper,"pins":[]});
        }
        Ok(Some(recipe))
    }
}

impl OutputView
{
    /// @brief 기존 개정의 저장 설정을 복사해 다시 열거나 명시적으로 새로 불러온다.
    pub(super) fn load_annotations(&mut self, expected: Uuid, cx: &mut App)
    {
        let saved = self.context["drawing_annotations"]["saved"].clone();
        self.annotations.enabled = !saved.is_null();
        self.annotations.expected = Some(expected);
        self.annotations.recipe = saved;
        self.annotations.reset_selection();
        if self.annotations.enabled
        {
            let paper = self.annotations.recipe["placement"]["paper"].clone();
            if !paper.is_null()
            {
                self.apply_annotation_paper(&paper,cx);
            }
            self.include_annotation_view();
            self.options["dimensions"] = Value::Bool(true);
        }
        self.invalidate();
    }

    fn apply_annotation_paper(&mut self, paper: &Value, cx: &mut App)
    {
        self.options["sheet"] = paper["sheet"].clone();
        self.options["orientation"] = paper["orientation"].clone();
        self.options["scale"] = paper["scale"].clone();
        let scale = paper["scale"].to_string();
        self.scale.update(cx,|note,cx| note.replace_value(&scale,cx));
        self.invalidate();
    }

    /// @brief 봉인 원본에서 지원하는 저장 뷰를 출력 뷰에 포함한다.
    pub(super) fn include_annotation_view(&mut self)
    {
        if !self.annotations.enabled
        {
            return;
        }
        let view = &self.annotations.recipe["view"];
        let supported = view["kind"] == "outline"
            || rows(&self.context["layers"]).iter().any(|layer| layer["id"] == view["layer_id"] && layer["role"] == "conductor");
        if supported && let Some(views) = self.options["views"].as_array_mut()
            && views.len() < 8 && !views.contains(view)
        {
            views.push(view.clone());
        }
    }

    fn toggle_annotations(&mut self) -> Result<()>
    {
        if self.annotations.recipe.is_null()
        {
            let view = rows(&self.options["views"]).iter().find(|view| self.annotation_view_title(view).is_some())
                .cloned().ok_or(Error::Schema("참조 치수에 사용할 기판 외형 또는 도체층 뷰를 선택하십시오."))?;
            self.annotations.recipe = json!({"view":view,"datum":{"kind":"board_origin","id":null},
                "style":"baseline","categories":["board"],"model_dimensions":[],"hole_table":false});
        }
        self.annotations.enabled = !self.annotations.enabled;
        if self.annotations.enabled
        {
            self.options["dimensions"] = Value::Bool(true);
        }
        self.annotations.reset_selection();
        self.invalidate();
        Ok(())
    }

    fn annotation_view_title(&self, view: &Value) -> Option<&str>
    {
        if view["kind"] == "outline"
        {
            return Some("기판 외형");
        }
        if view["kind"] != "layer"
        {
            return None;
        }
        rows(&self.context["layers"]).iter().find(|layer| layer["id"] == view["layer_id"] && layer["role"] == "conductor")?["name"].as_str()
    }

    fn apply_annotation_recipe(&mut self, project: &mut Project, cx: &App) -> Result<()>
    {
        self.require_pin_decision(cx)?;
        let expected = self.annotations.expected.ok_or(Error::Schema("치수 설정의 편집 기준 개정이 필요합니다."))?;
        let mut options = self.options.clone();
        if self.annotations.enabled
        {
            options["scale"] = json!(self.scale_number(cx)?);
        }
        let selected = self.annotations.build_recipe(&options)?.unwrap_or(Value::Null);
        let receipt = project.apply_drawing_annotations(expected,Uuid::new_v4(),&selected)?;
        self.annotations.expected = Some(receipt.new_revision);
        if !selected.is_null()
        {
            self.annotations.recipe = selected;
        }
        self.read_context(project,offset(&self.context,"snapshot_offset"))?;
        Ok(())
    }

    fn update_annotation(&mut self, key: &str, value: Value)
    {
        self.annotations.recipe[key] = value;
        self.invalidate();
    }

    fn toggle_annotation(&mut self, field: &str, item: Value) -> Result<()>
    {
        let choices = self.annotations.recipe[field].as_array_mut().ok_or(Error::Integrity("치수 선택 목록이 없습니다."))?;
        if let Some(index) = choices.iter().position(|chosen| *chosen == item)
        {
            choices.remove(index);
        }
        else
        {
            if field == "model_dimensions" && choices.len() >= 128
            {
                return Err(Error::Resource("한 뷰의 원본 치수는 최대 128개입니다."));
            }
            choices.push(item);
        }
        self.invalidate();
        Ok(())
    }

    pub(super) fn render_annotations(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.annotations;
        let saved = &self.context["drawing_annotations"]["saved"];
        let dirty = self.annotation_recipe_differs(cx) && !self.pin_pending(cx);
        let mut panel = div().flex().flex_col().gap_2().border_1().border_color(rgb(0xd3dce5)).rounded_md().p_2()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(section_title("참조 치수"))
                .child(tab("output-annotation-enabled","참조 치수 사용",190,form.enabled)
                    .on_click(drawing_change(cx,|view,_,_| view.toggle_annotations())))
                .when(dirty,|row| row.child(control("output-annotation-apply","치수 설정을 개정에 적용",191)
                    .on_click(drawing_change(cx,|view,project,cx| view.apply_annotation_recipe(project,cx)))))
                .when(dirty || !saved.is_null(),|row| row.child(control("output-annotation-load","현재 개정의 치수 설정 불러오기",192)
                    .on_click(drawing_change(cx,|view,project,cx| {
                        view.read_context(project,offset(&view.context,"snapshot_offset"))?;
                        view.load_annotations(project.head(),cx);
                        Ok(())
                    })))));
        if !form.enabled
        {
            return panel;
        }
        let recipe = &form.recipe;
        let available = rows(&self.options["views"]).iter().filter_map(|view| Some((self.annotation_view_title(view)?,view)));
        let mut views = div().flex().flex_wrap().gap_1();
        for (index,(name,view)) in available.enumerate()
        {
            let selected = view == &recipe["view"];
            let view = view.clone();
            views = views.child(choice(format!("output-annotation-view-{index}"),format!("치수 뷰 · {name}"),selected,193+index as isize)
                .on_click(drawing_change(cx,move |output,_,_| {
                    output.update_annotation("view",view.clone());
                    output.annotations.reset_selection();
                    Ok(())
                })));
        }
        let mut styles = div().flex().flex_wrap().gap_1();
        for (index,&(style,name)) in STYLES.iter().enumerate()
        {
            styles = styles.child(choice(format!("output-annotation-style-{style}"),name.to_owned(),recipe["style"] == style,203+index as isize)
                .on_click(drawing_change(cx,move |output,_,_| {
                    output.update_annotation("style",json!(style));
                    Ok(())
                })));
        }
        let mut kinds = div().flex().flex_wrap().gap_1();
        for (index,&(category,name)) in CATEGORIES.iter().enumerate()
        {
            let selected = rows(&recipe["categories"]).iter().any(|item| item == category);
            kinds = kinds.child(choice(format!("output-annotation-kind-{category}"),name.to_owned(),selected,207+index as isize)
                .on_click(drawing_change(cx,move |output,_,_| output.toggle_annotation("categories",json!(category)))));
        }
        panel = panel.child(views).child(styles)
            .child(kinds.child(tab("output-annotation-hole-table","홀 표",211,recipe["hole_table"] == true)
                .on_click(drawing_change(cx,|output,_,_| {
                    output.update_annotation("hole_table",json!(output.annotations.recipe["hole_table"] != true));
                    Ok(())
                }))))
            .child(self.render_datums(cx))
            .child(self.render_model_dimensions(cx));
        panel.child(self.render_position(cx))
    }

    fn annotation_recipe_differs(&self, cx: &App) -> bool
    {
        let saved = &self.context["drawing_annotations"]["saved"];
        let mut options = self.options.clone();
        if let Ok(scale) = self.scale_number(cx)
        {
            options["scale"] = json!(scale);
        }
        self.annotations.build_recipe(&options).map_or(true,|current| current.as_ref().unwrap_or(&Value::Null) != saved)
    }

    fn render_datums(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.annotations;
        let holes = rows(&self.context["drawing_annotations"]["datums"]);
        let start = form.datum_page;
        let choices = [("기판 원점",json!({"kind":"board_origin","id":null})),("외곽 최소점",json!({"kind":"board_min","id":null}))]
            .into_iter().map(|(name,value)| (name.to_owned(),value)).chain(holes.iter().skip(start).take(PER_PAGE).map(|hole| {
                (format!("홀 기준점 · {}",hole["name"].as_str().unwrap_or("이름 미기록 홀")),json!({"kind":"hole","id":hole["id"]}))
            }));
        let mut panel = div().flex().flex_col().gap_1().child(section_title("기준점"));
        let mut items = div().flex().flex_wrap().gap_1();
        for (index,(name,datum)) in choices.enumerate()
        {
            items = items.child(choice(format!("output-annotation-datum-{index}"),name,form.recipe["datum"] == datum,212+index as isize)
                .on_click(drawing_change(cx,move |view,_,_| {
                    view.update_annotation("datum",datum.clone());
                    Ok(())
                })));
        }
        panel = panel.child(items);
        if holes.len() > PER_PAGE
        {
            panel = panel.child(nav(cx,start,holes.len(),("output-datum-back","이전 기준점","output-datum-more","다음 기준점",222),
                |form,page| form.datum_page = page));
        }
        panel
    }

    fn render_model_dimensions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.annotations;
        let active = form.recipe["view"]["layer_id"].as_str().unwrap_or("outline");
        let dimensions = rows(&self.context["drawing_annotations"]["model_dimensions"]).iter()
            .filter(|row| rows(&row["views"]).iter().any(|view| view == active)).collect::<Vec<_>>();
        let start = form.model_page;
        let mut panel = div().flex().flex_col().gap_1().child(section_title("원본 치수"));
        let mut items = div().flex().flex_wrap().gap_1();
        for (index,row) in dimensions.iter().skip(start).take(PER_PAGE).enumerate()
        {
            let item = json!({"source_id":row["source_id"],"key":row["key"]});
            let name = format!("{} · {}",row["name"].as_str().unwrap_or_default(),row["label"].as_str().unwrap_or_default());
            let selected = rows(&form.recipe["model_dimensions"]).contains(&item);
            items = items.child(choice(format!("output-annotation-model-{index}"),name,selected,225+index as isize)
                .on_click(drawing_change(cx,move |view,_,_| view.toggle_annotation("model_dimensions",item.clone()))));
        }
        panel = panel.child(items);
        if dimensions.len() > PER_PAGE
        {
            panel = panel.child(nav(cx,start,dimensions.len(),("output-model-back","이전 원본 치수","output-model-more","다음 원본 치수",233),
                |form,page| form.model_page = page));
        }
        panel
    }
}

fn paper_settings(options: &Value) -> Value
{
    json!({"sheet":options["sheet"],"orientation":options["orientation"],"scale":options["scale"]})
}

fn same_paper(a: &Value, b: &Value) -> bool
{
    a["sheet"] == b["sheet"] && a["orientation"] == b["orientation"] && a["scale"].as_f64() == b["scale"].as_f64()
}

fn nav(cx: &mut Context<Workspace>, offset: usize, length: usize,
    (back,named_back,more,named_more,tab): (&'static str,&'static str,&'static str,&'static str,isize),
    set: impl Fn(&mut Form,usize) + Copy + 'static) -> Div
{
    div().flex().flex_wrap().gap_1()
        .when(offset > 0,|nav| nav.child(control(back,named_back,tab)
            .on_click(action(cx,move |view,_,_| {
                set(&mut view.annotations,offset.saturating_sub(PER_PAGE));
                Ok(())
            }))))
        .when(offset + PER_PAGE < length,|nav| nav.child(control(more,named_more,tab+1)
            .on_click(action(cx,move |view,_,_| {
                set(&mut view.annotations,offset+PER_PAGE);
                Ok(())
            }))))
}
