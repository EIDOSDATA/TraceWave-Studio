//! @brief 원문 관측과 사용자 수치를 구분해 기존 PCB에 새 상수 재료 후보를 만든다.

use super::{CatalogView, ReviewEditor};
use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Entity, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const FIELDS: [(&str, &str, &str, &str, &str); 3] = [
    ("epsilon_r", "Dk", "dk", "frequency_ghz", "상대 유전율"),
    ("tan_delta", "Df", "df", "df_frequency_ghz", "손실 탄젠트"),
    ("conductivity", "전도도", "", "", "전도도 S/m"),
];

#[derive(Clone, Copy, PartialEq)]
enum Mode
{
    Missing,
    Catalog,
    User,
}

struct PropertyInput
{
    mode: Mode,
    value: Entity<Note>,
    reason: Entity<Note>,
}

pub(super) struct MaterialEditor
{
    catalog_id: Value,
    observation: Value,
    expected_revision: Value,
    selection_id: Value,
    name: Entity<Note>,
    properties: [PropertyInput; 3],
    active: usize,
    layer: usize,
    layers: Vec<(String,String)>,
}

impl MaterialEditor
{
    /// @brief 검토를 다시 열 때 확인한 물성과 적용 층을 복원한다.
    pub(super) fn new(detail: &Value, context: &Value, previous: Option<&Value>, window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let observation = detail["item"].clone();
        let specification = previous.and_then(|input| input.get("specification")).unwrap_or(&Value::Null);
        let material = &specification["materials"][0];
        let expected_revision = previous.map_or_else(|| context["revision_id"].clone(), |input| input["expected_revision"].clone());
        let selection_id = previous.map_or_else(|| json!(Uuid::new_v4()), |input| input["selection_id"].clone());
        let initial_name = material["name"].as_str().or_else(|| observation["product"].as_str()).unwrap_or_default().to_owned();
        let name = cx.new(|cx| Note::new("catalog-material-name","새 재료 이름",cx).with_value(initial_name));
        let properties = FIELDS.map(|(key,_,_,_,name)| {
            let previous = &material["properties"][key];
            let mode = match previous["mode"].as_str()
            {
                Some("catalog") => Mode::Catalog,
                Some("user") => Mode::User,
                _ => Mode::Missing,
            };
            let number = previous["value"].as_f64().map(|number| number.to_string()).unwrap_or_default();
            let why = previous["reason"].as_str().filter(|_| mode == Mode::User).unwrap_or_default().to_owned();
            let value = cx.new(|cx| Note::new("catalog-material-value",name,cx).with_value(number));
            let reason = cx.new(|cx| Note::new("catalog-material-reason","사용자 값 근거",cx).with_value(why));
            PropertyInput {mode,value,reason}
        });
        let mut layers = vec![(String::new(),"층에 연결하지 않음".to_owned())];
        layers.extend(context["layers"].as_array().into_iter().flatten()
            .filter_map(|layer| Some((layer["id"].as_str()?.to_owned(),format!("{} ({}층)",layer["name"].as_str()?,layer["order"].as_u64()?+1)))));
        let layer = layers.iter().position(|(id,_)| specification["material_assignments"].get(id).is_some()).unwrap_or(0);
        name.read(cx).focus.clone().focus(window,cx);
        Self {catalog_id:detail["catalog_id"].clone(),observation,expected_revision,selection_id,name,properties,active:0,layer,layers}
    }

    /// @brief 새 재료와 선택한 기존 층 ID의 대응만 공개 PCB 검토 입력으로 전달한다.
    pub(super) fn input(&self, cx: &App) -> Result<Value>
    {
        let mut choices = json!({});
        for ((key,short,observed,_,_), property) in FIELDS.iter().zip(&self.properties)
        {
            let mut choice = match property.mode
            {
                Mode::Missing => json!({"mode":"missing","reason":format!("{short} 값을 미정으로 유지함")}),
                Mode::Catalog => json!({"mode":"catalog","reason":format!("선택한 원문 관측의 {short} 값을 채택함")}),
                Mode::User =>
                {
                    let value = property.value.read(cx).value().trim().parse::<f64>().ok().filter(|number| number.is_finite())
                        .ok_or(Error::Schema("직접 입력한 재료 물성에는 유한한 수치가 필요합니다."))?;
                    let reason = property.reason.read(cx).value().trim();
                    if reason.is_empty()
                    {
                        return Err(Error::Schema("직접 입력한 재료 물성의 근거를 입력하십시오."));
                    }
                    json!({"mode":"user","value":value,"reason":reason})
                }
            };
            if !observed.is_empty()
            {
                choice["record_id"] = self.observation["id"].clone();
            }
            choices[key] = choice;
        }
        let mut specification = json!({"catalog_id":self.catalog_id,"source":null,"materials":[{
            "key":"observation","name":self.name.read(cx).value().trim(),"properties":choices,
            "validity_hz":{"min":null,"max":null,"reason":"상수 모델의 적용 대역을 미정으로 유지함"}
        }]});
        if self.layer != 0
        {
            specification["material_assignments"][&self.layers[self.layer].0] = json!("observation");
        }
        Ok(json!({"expected_revision":self.expected_revision,"selection_id":self.selection_id,"specification":specification}))
    }

    pub(super) fn panel(&self, cx: &mut Context<CatalogView>) -> gpui::Stateful<gpui::Div>
    {
        let mut panel = div().id("catalog-material-input").accessibility_id("catalog-material-input").role(Role::Group)
            .aria_label("관측 물성 재료 설정").flex().flex_col().gap_2().child(self.name.clone());

        let mut tabs = div().id("catalog-material-properties").role(Role::TabList).aria_label("재료 설정 항목").flex().gap_1();
        for (index,title) in FIELDS.iter().map(|(_,title,_,_,_)| *title).chain(["적용 층"]).enumerate()
        {
            tabs = tabs.child(option("catalog-material-property",index,title.to_owned(),index == self.active,Role::Tab)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.active = index;
                        cx.notify();
                    }
                })));
        }
        panel = panel.child(tabs);
        if self.active == FIELDS.len()
        {
            panel = panel.child(self.layer_options(cx));
        }
        else
        {
            panel = panel.child(self.property_options(cx));
        }
        panel.child(div().flex().gap_2()
            .child(control("catalog-review-material","재료 후보 검토",24)
                .on_click(cx.listener(|view, _, _, cx| view.review_material(cx))))
            .child(control("catalog-close-material","이전 화면으로 돌아가기",25)
                .on_click(cx.listener(|view, _, window, cx| view.close_editor(window,cx)))))
    }

    fn property_options(&self, cx: &mut Context<CatalogView>) -> gpui::Div
    {
        let property = &self.properties[self.active];
        let (_,short,observed,frequency,_) = FIELDS[self.active];
        let mut fields = div().flex().flex_col().gap_2();
        let has_observation = self.observation[observed].as_f64().is_some();
        if !observed.is_empty()
        {
            let original = number_text(&self.observation[observed]);
            let ghz = self.observation[frequency].as_f64().map_or_else(|| "주파수 미정".to_owned(), |value| format!("{value} GHz"));
            fields = fields.child(label("catalog-material-observed",format!("관측 {short} {original} · {ghz}")));
        }
        let mut modes = div().flex().gap_1();
        for (index,(mode,title)) in [(Mode::Missing,"미정"),(Mode::Catalog,"관측값 사용"),(Mode::User,"직접 입력")].into_iter().enumerate()
        {
            if mode == Mode::Catalog && !has_observation
            {
                continue;
            }
            let active = self.active;
            modes = modes.child(option("catalog-material-mode",index,title.to_owned(),mode == property.mode,Role::Button)
                .on_click(cx.listener(move |view, _, window, cx| {
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.properties[active].mode = mode;
                        if mode == Mode::User
                        {
                            editor.properties[active].value.read(cx).focus.clone().focus(window,cx);
                        }
                        cx.notify();
                    }
                })));
        }
        fields.child(modes).when(property.mode == Mode::User, |fields| {
            fields.child(div().grid().grid_cols(2).gap_2().child(property.value.clone()).child(property.reason.clone()))
        })
    }

    fn layer_options(&self, cx: &mut Context<CatalogView>) -> gpui::Div
    {
        let mut layer_options = div().flex().flex_wrap().gap_1();
        for (index,(_,name)) in self.layers.iter().enumerate()
        {
            layer_options = layer_options.child(option("catalog-material-layer",index,name.clone(),index == self.layer,Role::Button)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.layer = index;
                        cx.notify();
                    }
                })));
        }
        layer_options
    }
}

fn option(id: &'static str, index: usize, name: String, selected: bool, role: Role) -> gpui::Stateful<gpui::Div>
{
    let spoken = if selected && role == Role::Button {format!("{name} 선택됨")} else {name.clone()};
    div().id((id,index)).accessibility_id(format!("{id}-{index}")).role(role).aria_label(spoken)
        .when(role == Role::Tab, |tab| tab.aria_selected(selected))
        .tab_index(30+index as isize).border_1().border_color(rgb(0x8298aa)).px_2().py_1().rounded(px(4.))
        .bg(rgb(if selected {0xdceaf8} else {0xf8fafc})).focus(|style| style.border_color(rgb(0x125ba3))).cursor_pointer()
        .child(name)
}

/// @brief 코어가 계산한 물성 수치, 층 연결과 출처 조건 경고를 채택 전에 보여준다.
pub(super) fn review_panel(candidate: &Value) -> gpui::Stateful<gpui::Div>
{
    let mut panel = div().id("catalog-material-review").accessibility_id("catalog-material-review").role(Role::Group)
        .aria_label("프로젝트 재료 후보").flex().flex_col().gap_1().child(section_title("프로젝트 재료 후보"));
    let id = &candidate["changes"]["materials"]["added"][0];
    if let Some(material) = candidate["candidate"]["materials"].as_array().into_iter().flatten().find(|material| material["id"] == *id)
    {
        panel = panel.child(label("catalog-material-candidate-name",material["name"].as_str().unwrap_or_default().to_owned()));
        for (index,(field,short,_,_,_)) in FIELDS.iter().enumerate()
        {
            let quantity = &material[field];
            let source = match quantity["status"].as_str()
            {
                Some("source_default") => "관측값",
                Some("user_entered") => "사용자 입력",
                _ => "미정",
            };
            let number = number_text(&quantity["value_si"]);
            let value = if quantity["value_si"].is_null() {source.to_owned()} else {format!("{number} · {source}")};
            let text = format!("{short} {value}");
            panel = panel.child(div().id(("catalog-material-candidate-property",index))
                .accessibility_id(format!("catalog-material-candidate-property-{index}")).role(Role::Label).aria_value(text.clone()).child(text));
        }
        let target = candidate["candidate_layers"].as_array().into_iter().flatten().find(|layer| layer["material_id"] == *id);
        let target = target.and_then(|layer| layer["name"].as_str()).map_or_else(
            || "층에 연결하지 않음".to_owned(),|name| format!("적용 층 {name}"));
        panel = panel.child(label("catalog-material-target",target))
            .child(label("catalog-material-band","상수 모델 적용 대역 미정".to_owned()));
    }
    for (index,issue) in candidate["issues"].as_array().into_iter().flatten().enumerate()
    {
        if let Some(message) = issue["message"].as_str()
        {
            let text = message.to_owned();
            panel = panel.child(div().id(("catalog-material-issue",index)).accessibility_id(format!("catalog-material-issue-{index}"))
                .role(Role::Label).aria_value(text.clone()).child(text));
        }
    }
    panel
}

fn number_text(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(),|number| number.to_string())
}
