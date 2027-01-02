//! @brief 선택한 카드에 선언된 배치층, 목표와 원래 수량을 직접 입력과 구분해 표시한다.

use super::super::{LiteratureView, Workspace, change, control, input_box, label, named_control, rows, section_title, string};
use super::target_key;
use gpui::{Context, Div, div, prelude::*, rgb};

/// @brief 선택 테두리를 초점이 떠나도 유지하고 초점이 돌아오면 밑줄과 더 진한 선을 쓴다.
fn selected_choice(button: gpui::Stateful<Div>) -> gpui::Stateful<Div>
{
    button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5))
        .focus(|style| crate::preferences::CommandFocus::new(None).apply(style))
}

impl LiteratureView
{
    /// @brief 초기식은 해당 카드의 내장 항목만 열며 직접 입력으로 돌아가면 이전 편집값을 복원한다.
    fn methods(&self, cx: &mut Context<Workspace>) -> Div
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let recipes = rows(&card["seed_recipes"]);
        let mut panel = div().min_w_0().flex().flex_col().gap_1().child(section_title("생성 방식"));
        if !recipes.is_empty()
        {
            let explicit = control("literature-explicit", "명시 치수", 90)
                .aria_selected(draft.recipe.is_none())
                .when(draft.recipe.is_none(), selected_choice)
                .on_click(change(self.review_frame, cx, |draft| draft.recipe = None));
            return panel.child(div().flex().flex_wrap().gap_1().child(self.method_choices[0].track(explicit))
                .children(recipes.iter().enumerate().map(|(index, recipe)|
                {
                    let selected = draft.recipe == Some(index);
                    let title = super::super::captions::note(string(&recipe["label"])).to_owned();
                    let button = named_control(format!("literature-recipe-{index}"), title, 91 + index as isize)
                        .min_w_0().max_w_full()
                        .aria_selected(selected)
                        .when(selected, selected_choice)
                        .on_click(change(self.review_frame, cx, move |draft| draft.recipe = Some(index)));
                    self.method_choices[index + 1].track(button).max_w_full()
                })));
        }
        let source = if card["reference_inputs"].is_object()
        {
            "원문 치수 또는 직접 입력 · 부분 기하"
        }
        else
        {
            "사용자 명시 치수"
        };
        panel = panel.child(label("literature-explicit-scope", source.to_owned()));
        if target_key(card).is_some() && !rows(&self.context["targets"]).is_empty()
        {
            let active = draft.target_size;
            panel = panel.child(div().flex().flex_wrap().gap_1()
                .child(self.method_choices[0].track(control("literature-direct-size", "치수 직접 입력", 90)
                    .aria_selected(!active).when(!active, selected_choice)
                    .on_click(change(self.review_frame, cx, |draft| draft.target_size = false))))
                .child(self.method_choices[1].track(control("literature-target-size", "선택한 목표의 자유공간 ¼파장", 91)
                    .aria_selected(active).when(active, selected_choice)
                    .on_click(change(self.review_frame, cx, |draft| draft.target_size = true))).max_w_full()));
        }
        panel
    }

    /// @brief 원문·직접 입력·계산값 중 화면과 동일한 종류만 요청에 넣는다.
    fn dimensions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let fields = rows(&card["input_fields"]);
        let mut panel = div().min_w_0().flex().flex_col().gap_2().child(section_title("배치와 치수"));
        for (index, field) in fields.iter().enumerate()
        {
            let key = string(&field["key"]);
            if (key == "length" && draft.recipe.is_some()) || (draft.target_size && target_key(card) == Some(key))
            {
                continue;
            }
            let item = &draft.fields[index];
            let source = &card["reference_inputs"][key];
            if !source.is_null()
            {
                let title = format!("{} · 원문 {} {}", string(&field["label"]),
                    string(&source["display_value"]), string(&field["display_unit"]));
                let tab = 100 + index as isize * 3;
                panel = panel.child(div().flex().flex_wrap().gap_1()
                    .child(named_control(format!("literature-original-{key}"), title, tab)
                        .aria_selected(item.from_card).when(item.from_card, selected_choice)
                        .on_click(change(self.review_frame, cx, move |draft| draft.fields[index].from_card = true)))
                    .child(named_control(format!("literature-custom-{key}"), format!("{} 직접 입력", string(&field["label"])), tab + 1)
                        .aria_selected(!item.from_card).when(!item.from_card, selected_choice)
                        .on_click(change(self.review_frame, cx, move |draft| draft.fields[index].from_card = false))));
            }
            if !item.from_card
            {
                panel = panel.child(input_box(index, item));
            }
        }
        if draft.recipe.is_some()
        {
            panel = panel.child(input_box(fields.len(), &draft.fields[fields.len()]))
                .child(input_box(fields.len() + 1, &draft.fields[fields.len() + 1]));
        }
        panel
    }

    /// @brief 입력값을 바꾸지 않고 보드에 실제로 존재하는 도체층만 선택할 수 있게 한다.
    pub(super) fn form(&self, cx: &mut Context<Workspace>) -> Div
    {
        let binding = self.drafts[self.selected].binding;
        let layers = rows(&self.context["bindings"]);
        div().flex().flex_col().gap_2().min_w_0().p_2()
            .child(section_title("배치할 도체층 · 필수"))
            .when(layers.is_empty(), |panel|
            {
                let message = "기판에 도체층을 먼저 지정하십시오.";
                panel.child(self.layer_choices[0].track(label("literature-no-layer", message.into())
                    .aria_label(message).tab_index(33).focus(|style| style.bg(rgb(0xdceaf8)))))
            })
            .child(div().flex().flex_wrap().gap_1().children(layers.iter().enumerate().map(|(index, row)|
            {
                let selected = binding == Some(index);
                let name = string(&row["label"]);
                let title = if selected
                {
                    format!("{name} · 선택됨")
                }
                else
                {
                    name.to_owned()
                };
                let button = named_control(format!("literature-layer-{index}"), title, 33 + index as isize)
                    .when(selected, selected_choice)
                    .on_click(change(self.review_frame, cx, move |draft| draft.binding = Some(index)));
                self.layer_choices[index].track(button)
            })))
            .child(self.target_controls(cx))
            .child(self.methods(cx))
            .child(self.dimensions(cx))
    }
}
