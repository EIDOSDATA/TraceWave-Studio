//! @brief G001 문헌 출처와 명시 입력을 네이티브 후보 검토에 연결한다.

use super::{Workspace, control, label, named_control, scroll_focus, section_title};
use crate::note::Note;
use gpui::{App, Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

const G001: &str = "literature.g001_nwp008_monopole";
const INPUTS: [(&str,&str,&str,&str);6] = [
    ("offset_x","배치 기준 X","mm",""),
    ("offset_y","배치 기준 Y","mm",""),
    ("length","도체 전체 길이","mm",""),
    ("width","선폭","mm",""),
    ("frequency","초기식 주파수","GHz","2.45"),
    ("assumption","사용자 가정과 적용 사유","",""),
];

pub(super) struct LiteratureView
{
    context: Value,
    card: Value,
    binding: Option<usize>,
    recipe: Option<usize>,
    card_length: bool,
    card_width: bool,
    inputs: [Entity<Note>;6],
    preview: Option<(Value,Value,Uuid)>,
    error: Option<String>,
    review_focus: FocusHandle,
    scroll: ScrollHandle,
    anchors: [ScrollAnchor;6],
    _changes: [Subscription;6],
    _field_scroll: [Subscription;6],
}

impl LiteratureView
{
    fn open(project: &Project, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let context = project.desktop_template_context()?;
        let card = rows(&context["cards"]).iter().find(|card| card["template_id"] == G001)
            .ok_or(Error::Integrity("내장 G001 문헌 카드를 읽지 못했습니다."))?.clone();
        let inputs = std::array::from_fn(|index| {
            let (key,title,unit,initial) = INPUTS[index];
            let name = if unit.is_empty() {title.to_owned()} else {format!("{title} · {unit}")};
            cx.new(|cx| Note::new(format!("literature-input-{key}"),name,cx)
                .with_tab_index(62+index as isize).with_value(initial.to_owned()))
        });
        let changes = std::array::from_fn(|index| cx.observe(&inputs[index], |_,_,cx| cx.notify()));
        let scroll = ScrollHandle::new();
        let anchors = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let field_scroll = std::array::from_fn(|index| {
            let focus = inputs[index].read(cx).focus.clone();
            scroll_focus(&focus,&anchors[index],window,cx)
        });
        Ok(Self {context,card,binding:None,recipe:None,card_length:true,card_width:true,
            inputs,preview:None,error:None,review_focus:cx.focus_handle().tab_index(72).tab_stop(true),
            scroll,anchors,_changes:changes,_field_scroll:field_scroll})
    }

    /// @brief 화면의 현재 입력을 검토 해시에 포함되는 명시 수량과 선택으로 구성한다.
    fn request(&self, cx: &App) -> Value
    {
        let quantity = |index: usize| json!({"value":self.inputs[index].read(cx).value(),"unit":INPUTS[index].2});
        let recipe = self.recipe.and_then(|index| rows(&self.card["seed_recipes"]).get(index));
        let length = if recipe.is_some()
        {
            json!({"source":"initial_estimate"})
        }
        else if self.card_length
        {
            json!({"source":"card"})
        }
        else
        {
            quantity(2)
        };
        let width = if self.card_width {json!({"source":"card"})} else {quantity(3)};
        let binding = self.binding.and_then(|index| rows(&self.context["bindings"]).get(index)).unwrap_or(&Value::Null);
        let mut input = json!({"expected_revision":self.context["expected_revision"],"instance_id":self.context["new_instance_id"],
            "mode":if recipe.is_some() {"initial_estimate"} else {"explicit_geometry"},
            "template":{"template_id":self.card["template_id"],"version":self.card["version"],"content_hash":self.card["content_hash"]},
            "binding":{"board_id":self.context["board"]["id"],"frame_id":self.context["frame_id"],
                "layer_id":binding["layer_id"],"material_id":binding["material_id"]},
            "target_refs":[],"port":null,"explicit_inputs":{"offset_x":quantity(0),"offset_y":quantity(1),"length":length,"width":width}});
        if let Some(recipe) = recipe
        {
            input["seed"] = json!({"recipe_id":recipe["id"],"frequency":quantity(4),"assumption":self.inputs[5].read(cx).value()});
        }
        input
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let card_name = self.card["name"].as_str().unwrap_or("G001");
        let recipe = self.recipe.and_then(|index| rows(&self.card["seed_recipes"]).get(index));
        let current = self.request(cx);
        let reviewed = self.preview.as_ref().filter(|(input,_,_)| input == &current);
        let mut panel = div().flex().flex_col().gap_2()
            .child(label("literature-card",card_name.to_owned()))
            .child(label("literature-card-source",format!("{} · {}",string(&self.card["evidence"]["geometry_id"]),string(&self.card["evidence"]["locator"]))))
            .child(label("literature-card-digest",format!("원문 SHA-256 {}",string(&self.card["evidence"]["sha256"]))))
            .child(section_title("배치와 입력"))
            .child(div().flex().flex_wrap().gap_2().children(rows(&self.context["bindings"]).iter().enumerate().map(|(index,row)| {
                named_control(format!("literature-layer-{index}"),string(&row["label"]).to_owned(),33+index as isize)
                    .aria_selected(self.binding == Some(index)).when(self.binding == Some(index), |button| button.bg(rgb(0xdceaf8)))
                    .on_click(change(cx,move |view| view.binding=Some(index)))
            })))
            .children([self.input(0),self.input(1)])
            .child(section_title("길이 방식"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("literature-explicit-card","문헌 길이 23 mm",52).aria_selected(self.recipe.is_none() && self.card_length)
                    .when(self.recipe.is_none() && self.card_length, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(change(cx,|view| { view.recipe=None; view.card_length=true; })))
                .child(control("literature-explicit-user","사용자 길이",53).aria_selected(self.recipe.is_none() && !self.card_length)
                    .when(self.recipe.is_none() && !self.card_length, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(change(cx,|view| { view.recipe=None; view.card_length=false; })))
                .children(rows(&self.card["seed_recipes"]).iter().enumerate().map(|(index,row)| {
                    named_control(format!("literature-recipe-{index}"),string(&row["label"]).to_owned(),54+index as isize)
                        .aria_selected(self.recipe == Some(index)).when(self.recipe == Some(index), |button| button.bg(rgb(0xdceaf8)))
                        .on_click(change(cx,move |view| view.recipe=Some(index)))
                })))
            .when(self.recipe.is_none() && !self.card_length, |panel| panel.child(self.input(2)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("literature-width-card","문헌 선폭 1.5 mm",58).aria_selected(self.card_width)
                    .when(self.card_width, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(change(cx,|view| view.card_width=true)))
                .child(control("literature-width-user","사용자 선폭",59).aria_selected(!self.card_width)
                    .when(!self.card_width, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(change(cx,|view| view.card_width=false))))
            .when(!self.card_width, |panel| panel.child(self.input(3)));
        if let Some(recipe) = recipe
        {
            panel = panel.child(self.input(4)).child(self.input(5))
                .child(label("literature-formula",format!("{} · {}",string(&recipe["formula"]),string(&recipe["frequency_scope"]))))
                .children(rows(&recipe["conditions"]).iter().enumerate().map(|(index,item)| {
                    label(format!("literature-condition-{index}"),string(item).to_owned())
                }));
        }
        if let Some((_,response,_)) = reviewed
        {
            panel = panel.child(self.evidence(response));
        }
        div().flex().flex_col().flex_1().min_h_0().p_3().gap_2()
            .child(section_title("G001 문헌 후보와 초기식"))
            .child(div().id("literature-scroll").flex_1().min_h_0().overflow_y_scroll()
                .track_scroll(&self.scroll).child(panel))
            .when_some(self.error.as_ref(), |panel,error| panel.child(div().id("literature-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("literature-review","후보 검토",72).track_focus(&self.review_focus)
                    .on_click(cx.listener(|workspace,_,_,cx| workspace.review_literature(cx))))
                .when(reviewed.is_some_and(|(_,response,_)| response["can_apply"] == true), |row| row.child(
                    control("literature-apply","검토한 도체 적용",73)
                        .on_click(cx.listener(|workspace,_,window,cx| workspace.apply_literature(window,cx)))))
                .child(control("literature-close","설계로 돌아가기",74)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.close_literature(window,cx)))))
    }

    fn input(&self, index: usize) -> Stateful<Div>
    {
        div().id(format!("literature-field-{index}")).anchor_scroll(Some(self.anchors[index].clone()))
            .child(self.inputs[index].clone())
    }

    /// @brief 검토에서 반환된 숫자와 차단 근거를 같은 패널에 표시한다.
    fn evidence(&self, review: &Value) -> Div
    {
        let mut panel = div().flex().flex_col().gap_1().child(section_title("고정 개정의 검토 결과"))
            .when_some(review["preview_hash"].as_str(), |panel,hash| panel
                .child(label("literature-hash",format!("검토 SHA-256 {hash}"))))
            .when_some(review["generation"]["summary"].as_str(), |panel,summary| panel
                .child(label("literature-generation",summary.to_owned())));
        let estimate = &review["initial_estimate"];
        if let (Some(length),Some(c0),Some(rounded)) = (estimate["length"]["value_si"].as_f64(),
            estimate["c0_m_per_s"].as_f64(),estimate["source_rounded_length_mm"].as_f64())
        {
            panel = panel.child(label("literature-estimate",format!("계산 길이 {:.7} mm · c0 {c0} m/s · 원문 반올림 {rounded} mm",length*1000.)));
        }
        panel.children(rows(&review["issues"]).iter().enumerate().map(|(index,issue)| {
            let command = format!("{} · {}",string(&issue["code"]),string(&issue["message"]));
            let field = match issue["details"]["field_path"].as_str()
            {
                Some("seed.assumption") => Some("사용자 가정과 적용 사유"),
                Some("seed.frequency") => Some("초기식 주파수"),
                Some("explicit_inputs.offset_x") => Some("배치 기준 X"),
                Some("explicit_inputs.offset_y") => Some("배치 기준 Y"),
                Some("explicit_inputs.length") => Some("도체 전체 길이"),
                Some("explicit_inputs.width") => Some("선폭"),
                Some("binding.layer_id") => Some("도체층"),
                _ => None,
            };
            let message = field.map_or(command.clone(),|field| format!("{field} · {command}"));
            div().id(format!("literature-issue-{index}")).role(Role::Alert).aria_label(message.clone()).child(message)
        }))
    }
}

impl Workspace
{
    pub(super) fn open_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match LiteratureView::open(&self.project,window,cx)
        {
            Ok(view) =>
            {
                let focus = view.inputs[0].read(cx).focus.clone();
                focus.focus(window,cx);
                self.literature = Some(view);
            }
            Err(error) => self.error=Some(error.to_string()),
        }
        cx.notify();
    }

    fn review_literature(&mut self, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.literature
        {
            let input = view.request(cx);
            view.error = None;
            view.preview = match self.project.preview_desktop_template(&input)
            {
                Ok(response) => Some((input,response,Uuid::new_v4())),
                Err(error) =>
                {
                    view.error=Some(error.to_string());
                    None
                }
            };
            if view.preview.is_some()
            {
                view.scroll.scroll_to_bottom();
            }
        }
        cx.notify();
    }

    fn apply_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else {return;};
        let input = view.request(cx);
        let Some((_,preview,command)) = view.preview.as_ref().filter(|(previous,preview,_)| *previous == input && preview["can_apply"] == true)
        else
        {
            return;
        };
        let mut input = input;
        input["preview_hash"] = preview["preview_hash"].clone();
        match self.project.apply_desktop_template(*command,&input).and_then(|_| self.sync_design(false))
        {
            Ok(()) => self.close_literature(window,cx),
            Err(error) =>
            {
                if let Some(view) = &mut self.literature
                {
                    view.error=Some(error.to_string());
                }
                cx.notify();
            }
        }
    }

    fn close_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.literature=None;
        self.focus_opened(window,cx);
        cx.notify();
    }
}

fn change(cx: &mut Context<Workspace>, edit: impl Fn(&mut LiteratureView)+'static)
    -> impl Fn(&gpui::ClickEvent,&mut Window,&mut App)+'static
{
    cx.listener(move |workspace,_,_,cx| {
        if let Some(view) = &mut workspace.literature
        {
            edit(view);
            view.preview=None;
            view.error=None;
            cx.notify();
        }
    })
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[],Vec::as_slice)
}

fn string(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}
