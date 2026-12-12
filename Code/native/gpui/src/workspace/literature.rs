//! @brief 기하 카드의 원문과 카드별 편집 초안을 분리하고 검토한 후보만 적용한다.

mod cards;
mod departure;
mod review;

use super::{Workspace, control, label, named_control, scroll_focus, section_title};
use crate::note::Note;
use gpui::{App, Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

const G001: &str = "literature.g001_nwp008_monopole";

struct Field
{
    note: Entity<Note>,
    anchor: ScrollAnchor,
    from_card: bool,
    initial_source: bool,
    initial: String,
    _changed: Subscription,
    _focused: Subscription,
}

struct Draft
{
    fields: Vec<Field>,
    binding: Option<usize>,
    recipe: Option<usize>,
    target: Option<usize>,
}

pub(super) struct LiteratureView
{
    context: Value,
    selected: usize,
    drafts: Vec<Draft>,
    editing: bool,
    details: bool,
    search: Entity<Note>,
    _search_changed: Subscription,
    picking: Option<Uuid>,
    notice: Option<String>,
    preview: Option<(Value, Value, Uuid)>,
    error: Option<String>,
    review_focus: FocusHandle,
    stay_focus: FocusHandle,
    closing: Option<bool>,
    before: Value,
    show_before: bool,
    refresh_error: Option<String>,
    scroll: ScrollHandle,
    card_scroll: ScrollHandle,
}

/// @brief 입력한 수량과 원문 치수 선택을 별개의 값으로 보존한다.
fn dimension(field: &Value, text: &str, from_card: bool, estimated: bool) -> Value
{
    if estimated && field["key"] == "length"
    {
        json!({"source":"initial_estimate"})
    }
    else if from_card
    {
        json!({"source":"card"})
    }
    else
    {
        json!({"value":text, "unit":field["display_unit"]})
    }
}

impl Draft
{
    /// @brief 각 카드의 입력 순서와 단위는 Rust 코어가 보낸 명세를 따른다.
    fn new(card: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut fields = Vec::new();
        let mut add = |key: &str, name: String, initial: &str, from_card: bool|
        {
            let tab = 100 + fields.len() as isize * 3;
            let note = cx.new(|cx|
            {
                Note::new(format!("literature-input-{key}"), name, cx)
                    .with_tab_index(tab + 2).with_value(initial.to_owned())
            });
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let focused = scroll_focus(&note.read(cx).focus.clone(), &anchor, window, cx);
            let changed = cx.observe(&note, |workspace, _, cx|
            {
                if let Some(view) = &mut workspace.literature
                {
                    view.invalidate_if_changed(cx);
                }
                cx.notify();
            });
            fields.push(Field {
                note, anchor, from_card, initial_source: from_card, initial: initial.to_owned(),
                _changed: changed, _focused: focused,
            });
        };
        for field in rows(&card["input_fields"])
        {
            let key = string(&field["key"]);
            let name = format!("{} · {}", string(&field["label"]), string(&field["display_unit"]));
            add(key, name, "", !card["reference_inputs"][key].is_null());
        }
        if !rows(&card["seed_recipes"]).is_empty()
        {
            add("frequency", "초기식 주파수 · GHz".into(), "2.45", false);
            add("assumption", "사용자 가정과 적용 사유".into(), "", false);
        }
        Self { fields, binding: None, recipe: None, target: None }
    }
}

impl LiteratureView
{
    /// @brief 개정과 카드 목록을 한 번에 읽고 사용자 입력 없이 프로젝트를 변경하지 않는다.
    fn open(project: &Project, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let context = project.desktop_template_context()?;
        let cards = rows(&context["cards"]);
        let selected = cards.iter().position(|card| card["template_id"] == G001)
            .ok_or(Error::Integrity("내장 G001 문헌 카드를 읽지 못했습니다."))?;
        let scroll = ScrollHandle::new();
        let drafts = cards.iter().map(|card| Draft::new(card, &scroll, window, cx)).collect();
        let search = cx.new(|cx| Note::new("literature-search", "카드 이름 또는 문헌 번호", cx).with_tab_index(32));
        let changed = cx.observe(&search, |_, _, cx| cx.notify());
        Ok(Self {
            context, selected, drafts, editing: false, details: false, search, _search_changed: changed,
            picking: None, notice: None, preview: None, error: None, scroll, card_scroll: ScrollHandle::new(),
            review_focus: cx.focus_handle().tab_index(160).tab_stop(true),
            stay_focus: cx.focus_handle().tab_index(70).tab_stop(true),
            closing: None, before: Value::Null, show_before: false, refresh_error: None,
        })
    }

    /// @brief 선택한 카드의 원문 사본은 편집 초안과 독립적으로 조회한다.
    fn card(&self) -> &Value
    {
        &self.context["cards"][self.selected]
    }

    /// @brief 화면에 활성화된 입력의 조합이 끝났을 때만 후보 요청을 구성한다.
    fn request(&self, cx: &App) -> Option<Value>
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let recipe = draft.recipe.and_then(|index| rows(&card["seed_recipes"]).get(index));
        let fields = rows(&card["input_fields"]);
        let mut values = json!({});
        for (index, field) in fields.iter().enumerate()
        {
            let item = &draft.fields[index];
            let key = string(&field["key"]);
            let mut value = "";
            if !item.from_card && !(recipe.is_some() && key == "length")
            {
                value = item.note.read(cx).committed_value()?;
            }
            values[key] = dimension(field, value, item.from_card, recipe.is_some());
        }
        let binding = draft.binding.and_then(|index| rows(&self.context["bindings"]).get(index)).unwrap_or(&Value::Null);
        let targets = review::target_refs(&self.context["targets"], draft.target)?;
        let mode = if recipe.is_some()
        {
            "initial_estimate"
        }
        else
        {
            "explicit_geometry"
        };
        let mut input = json!({"expected_revision":self.context["expected_revision"], "instance_id":self.context["new_instance_id"],
            "mode":mode,
            "template":{"template_id":card["template_id"], "version":card["version"], "content_hash":card["content_hash"]},
            "binding":{"board_id":self.context["board"]["id"], "frame_id":self.context["frame_id"],
                "layer_id":binding["layer_id"], "material_id":binding["material_id"]},
            "target_refs":targets, "port":null, "explicit_inputs":values});
        if let Some(recipe) = recipe
        {
            input["seed"] = json!({"recipe_id":recipe["id"],
                "frequency":{"value":draft.fields[fields.len()].note.read(cx).committed_value()?, "unit":"GHz"},
                "assumption":draft.fields[fields.len()+1].note.read(cx).committed_value()?});
        }
        Some(input)
    }

    /// @brief 편집 중 과거 값으로 돌아와도 폐기한 적용 권한을 복원하지 않는다.
    fn invalidate_if_changed(&mut self, cx: &App)
    {
        if let Some((before, _, _)) = &self.preview
        {
            if self.request(cx).as_ref() != Some(before)
            {
                self.preview = None;
            }
        }
    }

    /// @brief 선택한 카드에만 속하는 명시 치수와 초기식 선택지를 렌더링한다.
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.closing.is_some()
        {
            return self.confirm_departure(cx);
        }
        if let Some(error) = &self.refresh_error
        {
            return div().flex().flex_col().gap_3().p_3()
                .child(section_title("도체 적용 완료 · 재조회 필요"))
                .child(label("literature-reload-error", error.clone()))
                .child(control("literature-reload", "다시 조회", 160).track_focus(&self.review_focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.reload_applied(window, cx))))
                .child(control("literature-close", "설계로 돌아가기", 162)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.close_literature(window, cx))));
        }
        if let Some((input, review, _)) = &self.preview
        {
            if self.request(cx).as_ref() == Some(input)
            {
                return self.render_review(input, review, cx);
            }
        }
        if !self.editing
        {
            return self.render_cards(cx);
        }
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let fields = rows(&card["input_fields"]);
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("배치할 도체층"))
            .child(div().flex().flex_wrap().gap_2().children(rows(&self.context["bindings"]).iter().enumerate().map(|(index, row)|
            {
                named_control(format!("literature-layer-{index}"), string(&row["label"]).to_owned(), 33 + index as isize)
                    .aria_selected(draft.binding == Some(index)).when(draft.binding == Some(index), |b| b.bg(rgb(0xdceaf8)))
                    .on_click(change(cx, move |draft| draft.binding = Some(index)))
            })));
        if rows(&self.context["bindings"]).is_empty()
        {
            panel = panel.child(label("literature-no-layer", "기판에 도체층을 먼저 지정하십시오.".into()));
        }
        panel = panel.child(self.target_controls(cx));
        if !rows(&card["seed_recipes"]).is_empty()
        {
            panel = panel.child(section_title("후보 방식"))
                .child(div().flex().flex_wrap().gap_2()
                    .child(control("literature-explicit", "명시 치수", 80)
                        .aria_selected(draft.recipe.is_none()).when(draft.recipe.is_none(), |b| b.bg(rgb(0xdceaf8)))
                        .on_click(change(cx, |draft| draft.recipe = None)))
                    .children(rows(&card["seed_recipes"]).iter().enumerate().map(|(index, row)|
                    {
                        named_control(format!("literature-recipe-{index}"), string(&row["label"]).to_owned(), 81 + index as isize)
                            .aria_selected(draft.recipe == Some(index)).when(draft.recipe == Some(index), |b| b.bg(rgb(0xdceaf8)))
                            .on_click(change(cx, move |draft| draft.recipe = Some(index)))
                    })));
        }
        for (index, field) in fields.iter().enumerate()
        {
            let key = string(&field["key"]);
            let source = &card["reference_inputs"][key];
            let item = &draft.fields[index];
            if key == "length" && draft.recipe.is_some()
            {
                continue;
            }
            if !source.is_null()
            {
                let original = format!("{} · 원문 {} {}", string(&field["label"]), string(&source["display_value"]),
                    string(&field["display_unit"]));
                let tab = 100 + index as isize * 3;
                panel = panel.child(div().flex().flex_wrap().gap_2()
                    .child(named_control(format!("literature-original-{key}"), original, tab)
                        .aria_selected(item.from_card).when(item.from_card, |b| b.bg(rgb(0xdceaf8)))
                        .on_click(change(cx, move |draft| draft.fields[index].from_card = true)))
                    .child(named_control(format!("literature-custom-{key}"), format!("{} 직접 입력", string(&field["label"])), tab + 1)
                        .aria_selected(!item.from_card).when(!item.from_card, |b| b.bg(rgb(0xdceaf8)))
                        .on_click(change(cx, move |draft| draft.fields[index].from_card = false))));
            }
            if !item.from_card
            {
                panel = panel.child(input_box(index, item));
            }
        }
        if let Some(index) = draft.recipe
        {
            let recipe = &card["seed_recipes"][index];
            panel = panel.child(input_box(fields.len(), &draft.fields[fields.len()]))
                .child(input_box(fields.len()+1, &draft.fields[fields.len()+1]))
                .child(label("literature-formula", format!("{} · {}", string(&recipe["formula"]), string(&recipe["frequency_scope"]))))
                .children(rows(&recipe["conditions"]).iter().enumerate().map(|(index, item)|
                {
                    label(format!("literature-condition-{index}"), string(item).to_owned())
                }));
        }
        div().flex().flex_col().flex_1().min_h_0().p_3().gap_2()
            .child(section_title(format!("입력 / 초기식   ·   {}", string(&card["name"]))))
            .child(div().id("literature-scroll").flex_1().min_h_0().overflow_y_scroll()
                .track_scroll(&self.scroll).child(panel))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("literature-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("literature-back", "카드 선택", 159)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.show_cards(window, cx))))
                .child(control("literature-review", "후보 검토", 160).track_focus(&self.review_focus)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.review_literature(cx))))
                .child(control("literature-close", "설계로 돌아가기", 162)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.close_literature(window, cx)))))
    }

    /// @brief 검토에서 반환된 숫자와 차단 근거를 같은 패널에 표시한다.
    fn evidence(&self, review: &Value) -> Div
    {
        let panel = div().flex().flex_col().gap_1().child(section_title("고정 개정의 검토 결과"))
            .when_some(review["preview_hash"].as_str(), |panel,hash| panel
                .child(label("literature-hash",format!("검토 SHA-256 {hash}"))))
            .when_some(review["generation"]["summary"].as_str(), |panel,summary| panel
                .child(label("literature-generation",summary.to_owned())));
        panel.children(rows(&review["issues"]).iter().enumerate().map(|(index, issue)|
        {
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
                Some("target_refs") => Some("연결할 목표"),
                _ => None,
            };
            let message = field.map_or(command.clone(),|field| format!("{field} · {command}"));
            div().id(format!("literature-issue-{index}")).role(Role::Alert).aria_label(message.clone()).child(message)
        }))
    }
}

impl Workspace
{
    /// @brief 문헌 카드 검색에 초점을 두고 전체 목록을 연다.
    pub(super) fn open_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match LiteratureView::open(&self.project,window,cx)
        {
            Ok(view) =>
            {
                let focus = view.search.read(cx).focus.clone();
                focus.focus(window,cx);
                self.literature = Some(view);
            }
            Err(error) => self.error=Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 검토는 개정 변경 없이 실행하고 결과별 명령 키를 보관한다.
    fn review_literature(&mut self, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.literature
        {
            let Some(input) = view.request(cx) else
            {
                view.preview = None;
                view.error = Some("한글 입력을 확정한 뒤 다시 검토하십시오.".into());
                cx.notify();
                return;
            };
            view.error = None;
            view.show_before = false;
            view.preview = match self.project.preview_desktop_template(&input)
            {
                Ok(response) =>
                {
                    if response["can_apply"] == true
                    {
                        match self.project.design_scene(self.project.head())
                        {
                            Ok(scene) => view.before = scene,
                            Err(error) =>
                            {
                                view.preview = None;
                                view.error = Some(error.to_string());
                                cx.notify();
                                return;
                            }
                        }
                    }
                    Some((input, response, Uuid::new_v4()))
                }
                Err(error) =>
                {
                    view.error=Some(error.to_string());
                    None
                }
            };
        }
        cx.notify();
    }

    /// @brief 검토한 요청과 현재 입력이 일치해야 한 번만 적용한다.
    fn apply_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else
        {
            return;
        };
        let Some(input) = view.request(cx) else
        {
            return;
        };
        let Some((_,preview,command)) = view.preview.as_ref().filter(|(previous,preview,_)| *previous == input && preview["can_apply"] == true)
        else
        {
            return;
        };
        let mut input = input;
        input["preview_hash"] = preview["preview_hash"].clone();
        if let Err(error) = self.project.apply_desktop_template(*command, &input)
        {
            view.error = Some(error.to_string());
            cx.notify();
            return;
        }
        view.preview = None;
        view.drafts[view.selected] = Draft::new(view.card(), &view.scroll, window, cx);
        self.reload_applied(window, cx);
    }

    /// @brief 적용한 명령을 재실행하지 않고 설계와 남은 입력의 기준 개정만 갱신한다.
    fn reload_applied(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let result = self.sync_design(false).and_then(|_| self.project.desktop_template_context());
        let Some(view) = &mut self.literature else
        {
            return;
        };
        match result
        {
            Ok(_) if !view.has_other_edits(cx) =>
            {
                self.finish_literature(window, cx);
                return;
            }
            Ok(context) if context["cards"] == view.context["cards"] &&
                context["bindings"] == view.context["bindings"] && context["targets"] == view.context["targets"] =>
            {
                view.context = context;
                view.refresh_error = None;
                self.show_cards(window, cx);
                if let Some(view) = &mut self.literature
                {
                    view.notice = Some("도체를 적용했습니다. 다른 카드의 미적용 입력은 유지했습니다. 설계 화면에서 개정을 저장하십시오.".into());
                }
                return;
            }
            Ok(_) => view.refresh_error = Some("기준 카드·층·목표가 변경되어 미적용 초안의 연결을 중단했습니다.".into()),
            Err(error) => view.refresh_error = Some(format!("적용된 개정을 다시 읽지 못했습니다. {error}")),
        }
        view.review_focus.focus(window, cx);
        cx.notify();
    }

    /// @brief 적용 또는 폐기 확인을 마친 뒤 본창에 초점을 복원한다.
    fn finish_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.literature=None;
        self.focus_opened(window,cx);
        cx.notify();
    }
}

/// @brief 편집란이 초점을 받으면 해당 줄로 스크롤한다.
fn input_box(index: usize, field: &Field) -> gpui::Stateful<Div>
{
    div().id(format!("literature-field-{index}")).anchor_scroll(Some(field.anchor.clone()))
        .child(field.note.clone())
}

/// @brief 원문과 사용자 치수 선택을 변경하면 이전 검토를 폐기한다.
fn change(cx: &mut Context<Workspace>, edit: impl Fn(&mut Draft) + 'static)
    -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static
{
    cx.listener(move |workspace, _, _, cx|
    {
        if let Some(view) = &mut workspace.literature
        {
            edit(&mut view.drafts[view.selected]);
            view.preview = None;
            view.error = None;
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
