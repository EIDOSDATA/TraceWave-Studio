//! @brief 원문 관측과 사용자 수치를 구분해 기존 PCB에 새 상수 재료 후보를 만든다.

use super::{CatalogView, ReviewEditor};
use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Entity, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Catalog, Error, Result};
use uuid::Uuid;

const FIELDS: [(&str, &str, &str, &str, &str); 3] = [
    ("epsilon_r", "Dk", "dk", "frequency_ghz", "상대 유전율"),
    ("tan_delta", "Df", "df", "df_frequency_ghz", "손실 탄젠트"),
    ("conductivity", "전도도", "", "", "전도도 (S·m⁻¹)"),
];
const UNSPECIFIED_BAND_REASON: &str = "상수 모델의 적용 대역을 미정으로 유지함";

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
    observation: Option<Value>,
}

struct ModelBand
{
    min: Entity<Note>,
    max: Entity<Note>,
    reason: Entity<Note>,
}

struct ObservationSearch
{
    query: Entity<Note>,
    open: bool,
    page: Option<(String, Value)>,
}

/// @brief 후보에 넣지 않은 물성 원문과 근거는 자료 창의 현재 검토에서만 유지한다.
pub(super) type Deferred = [Option<(String, String)>; FIELDS.len()];

pub(super) struct MaterialEditor
{
    catalog_id: Value,
    expected_revision: Value,
    selection_id: Value,
    name: Entity<Note>,
    properties: [PropertyInput; 3],
    band: ModelBand,
    search: ObservationSearch,
    active: usize,
    layer: usize,
    layers: Vec<(String,String)>,
}

impl MaterialEditor
{
    /// @brief 미정이나 관측값을 골라도 숨긴 직접 입력을 공개 명세와 분리해 보존한다.
    pub(super) fn deferred(&self, cx: &App) -> Deferred
    {
        std::array::from_fn(|index|
        {
            let property = &self.properties[index];
            let value = property.value.read(cx).value();
            let reason = property.reason.read(cx).value();
            if property.mode == Mode::User || (value.is_empty() && reason.is_empty())
            {
                return None;
            }
            Some((value.to_owned(), reason.to_owned()))
        })
    }

    /// @brief 재검토할 때 수치만 복원하고 당시 선택한 미정·관측값 모드는 바꾸지 않는다.
    pub(super) fn restore_deferred(&self, deferred: &Deferred, cx: &mut App)
    {
        for (property, pending) in self.properties.iter().zip(deferred)
        {
            if let Some((value, reason)) = pending
            {
                property.value.update(cx, |input, cx| input.replace_value(value, cx));
                property.reason.update(cx, |input, cx| input.replace_value(reason, cx));
            }
        }
    }

    /// @brief 물성 탭과 관측 원문을 바꿀 때 모든 사용자 입력의 조합 상태를 살핀다.
    pub(super) fn inputs(&self) -> Vec<&Entity<Note>>
    {
        let mut inputs = vec![&self.name, &self.band.min, &self.band.max, &self.band.reason, &self.search.query];
        for property in &self.properties
        {
            inputs.extend([&property.value, &property.reason]);
        }
        inputs
    }
    /// @brief 검토를 다시 열 때 확인한 물성과 적용 층을 복원한다.
    pub(super) fn new(detail: &Value, context: &Value, previous: Option<&Value>, catalog: &Catalog,
        window: &mut Window, cx: &mut Context<CatalogView>) -> Result<Self>
    {
        let (specification, material) = previous.map_or((&Value::Null, &Value::Null), |input| {
            (&input["specification"], &input["specification"]["materials"][0])
        });
        let catalog_id = previous.map_or_else(|| detail["catalog_id"].clone(), |_| specification["catalog_id"].clone());
        let expected_revision = previous.map_or_else(|| context["revision_id"].clone(), |input| input["expected_revision"].clone());
        let selection_id = previous.map_or_else(|| json!(Uuid::new_v4()), |input| input["selection_id"].clone());
        let initial_name = material["name"].as_str().or_else(|| detail["item"]["product"].as_str()).unwrap_or_default().to_owned();
        let name = cx.new(|cx| Note::new("catalog-material-name","새 재료 이름",cx).with_value(initial_name));
        let mut properties = FIELDS.map(|(key,_,_,_,name)| {
            let previous = &material["properties"][key];
            let mode = match previous["mode"].as_str()
            {
                Some("catalog") => Mode::Catalog,
                Some("user") => Mode::User,
                _ => Mode::Missing,
            };
            let number = previous["value"].as_f64().map(|number| number.to_string()).unwrap_or_default();
            let why = previous["reason"].as_str().filter(|_| mode == Mode::User).unwrap_or_default().to_owned();
            let value = cx.new(|cx| Note::new(format!("catalog-material-{key}-value"),name,cx).with_value(number));
            let reason = cx.new(|cx| Note::new(format!("catalog-material-{key}-reason"),"사용자 값 근거",cx).with_value(why));
            PropertyInput {mode,value,reason,observation:None}
        });
        for ((key,_,_,_,_), property) in FIELDS[..2].iter().zip(&mut properties)
        {
            let record = &material["properties"][key]["record_id"];
            property.observation = if previous.is_none() || (*record == detail["item"]["id"] && catalog_id == detail["catalog_id"])
            {
                Some(detail.clone())
            }
            else if record.is_string()
            {
                Some(observation_detail(catalog,&catalog_id,record)?)
            }
            else
            {
                None
            };
        }
        let validity = &material["validity_hz"];
        let band_edge = |value: &Value| value.as_f64().map(|number| number.to_string()).unwrap_or_default();
        let prior_reason = validity["reason"].as_str().filter(|reason| {
            *reason != UNSPECIFIED_BAND_REASON || !validity["min"].is_null() || !validity["max"].is_null()
        }).unwrap_or_default().to_owned();
        let band = ModelBand {
            min:cx.new(|cx| Note::new("catalog-material-band-min","적용 대역 하한 Hz",cx).with_value(band_edge(&validity["min"]))),
            max:cx.new(|cx| Note::new("catalog-material-band-max","적용 대역 상한 Hz",cx).with_value(band_edge(&validity["max"]))),
            reason:cx.new(|cx| Note::new("catalog-material-band-reason","적용 대역 근거",cx).with_value(prior_reason)),
        };
        let search = ObservationSearch {
            query:cx.new(|cx| Note::new("catalog-material-observation-query","관측 제품 또는 기록 ID",cx)),
            open:false,page:None,
        };
        let mut layers = vec![(String::new(),"층에 연결하지 않음".to_owned())];
        layers.extend(context["layers"].as_array().into_iter().flatten()
            .filter_map(|layer| Some((layer["id"].as_str()?.to_owned(),format!("{} ({}층)",layer["name"].as_str()?,layer["order"].as_u64()?+1)))));
        let layer = layers.iter().position(|(id,_)| specification["material_assignments"].get(id).is_some()).unwrap_or(0);
        name.read(cx).focus.clone().focus(window,cx);
        Ok(Self {catalog_id,expected_revision,selection_id,name,properties,band,search,active:0,layer,layers})
    }

    /// @brief 새 재료와 선택한 기존 층 ID의 대응만 공개 PCB 검토 입력으로 전달한다.
    pub(super) fn input(&self, cx: &App) -> Result<Value>
    {
        let mut choices = json!({});
        for ((key,short,_,_,_), property) in FIELDS.iter().zip(&self.properties)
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
            if let Some(observation) = &property.observation
            {
                choice["record_id"] = observation["item"]["id"].clone();
            }
            choices[key] = choice;
        }
        let min = optional_boundary(self.band.min.read(cx).value())?;
        let max = optional_boundary(self.band.max.read(cx).value())?;
        let mut reason = self.band.reason.read(cx).value().trim();
        if reason.is_empty()
        {
            if min.is_some() || max.is_some()
            {
                return Err(Error::Schema("직접 입력한 적용 대역의 근거를 입력하십시오."));
            }
            reason = UNSPECIFIED_BAND_REASON;
        }
        let mut specification = json!({"catalog_id":self.catalog_id,"source":null,"materials":[{
            "key":"observation","name":self.name.read(cx).value().trim(),"properties":choices,
            "validity_hz":{"min":min,"max":max,"reason":reason}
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
        for (index,title) in FIELDS.iter().map(|(_,title,_,_,_)| *title).chain(["적용 층","적용 대역"]).enumerate()
        {
            tabs = tabs.child(option("catalog-material-property",index,title.to_owned(),index == self.active,Role::Tab)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if !view.committed(window, cx)
                    {
                        return;
                    }
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.active = index;
                        editor.search.open = false;
                        editor.search.page = None;
                        cx.notify();
                    }
                })));
        }
        panel = panel.child(tabs);
        if self.active == FIELDS.len()
        {
            panel = panel.child(self.layer_options(cx));
        }
        else if self.active == FIELDS.len() + 1
        {
            panel = panel.child(div().flex().flex_col().gap_2()
                .child(div().grid().grid_cols(2).gap_2().child(self.band.min.clone()).child(self.band.max.clone()))
                .child(self.band.reason.clone()));
        }
        else
        {
            panel = panel.child(self.property_options(cx));
        }
        panel.child(div().flex().gap_2()
            .child(control("catalog-review-material","재료 후보 검토",24)
                .on_click(cx.listener(|view, _, window, cx| view.review_material(window, cx))))
            .child(control("catalog-close-material","이전 화면으로 돌아가기",25)
                .on_click(cx.listener(|view, _, window, cx| view.request(super::Destination::Return, window, cx)))))
    }

    fn property_options(&self, cx: &mut Context<CatalogView>) -> gpui::Div
    {
        let property = &self.properties[self.active];
        let (_,short,observed,frequency,_) = FIELDS[self.active];
        let mut fields = div().flex().flex_col().gap_2();
        if !observed.is_empty()
        {
            if let Some(detail) = &property.observation
            {
                let item = &detail["item"];
                let text = observation_label(item,short,observed,frequency);
                let method = detail["properties"]["properties"][observed]["method"]["value"].as_str().unwrap_or("미정");
                let axis = detail["properties"]["record_context"]["axis"].as_str().unwrap_or("미정");
                fields = fields.child(label("catalog-material-observed",text))
                    .child(label("catalog-material-conditions",format!("시험법 {method} · 방향 {axis}")))
                    .child(label("catalog-material-source-digest",format!("SHA-256 {}",item["raw_sha256"].as_str().unwrap_or(""))));
            }
            fields = fields.child(self.observation_picker(cx));
        }
        let has_observation = property.observation.as_ref().is_some_and(|detail| detail["item"][observed].is_number());
        let mut modes = div().flex().gap_1();
        for (index,(mode,title)) in [(Mode::Missing,"미정"),(Mode::Catalog,"관측값 사용"),(Mode::User,"직접 입력")].into_iter().enumerate()
        {
            if mode == Mode::Catalog && !has_observation
            {
                continue;
            }
            let active = self.active;
            modes = modes.child(option("catalog-material-mode",index,title.to_owned(),mode == property.mode,Role::Button)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if !view.committed(window, cx)
                    {
                        return;
                    }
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

    fn observation_picker(&self, cx: &mut Context<CatalogView>) -> gpui::Div
    {
        let mut panel = div().flex().flex_col().gap_1();
        if !self.search.open
        {
            return panel.child(control("catalog-material-open-search","다른 관측 찾기",38)
                .on_click(cx.listener(|view, _, window, cx| {
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.search.open = true;
                        editor.search.query.read(cx).focus.clone().focus(window,cx);
                        cx.notify();
                    }
                })));
        }
        let mut actions = div().flex().gap_2().child(control("catalog-material-search","관측 검색",39)
            .on_click(cx.listener(|view, _, window, cx| view.search_material_observations(window, None,cx))));
        if let Some((query,page)) = &self.search.page
        {
            if let Some(offset) = page["next_offset"].as_u64()
            {
                let query = query.clone();
                actions = actions.child(control("catalog-material-next-observation","다음 관측",40)
                    .on_click(cx.listener(move |view, _, window, cx| view.search_material_observations(window, Some((&query,offset)),cx))));
            }
        }
        panel = panel.child(self.search.query.clone()).child(actions);
        if let Some((_,page)) = &self.search.page
        {
            if page["returned_count"] == 0
            {
                panel = panel.child(label("catalog-material-search-empty","일치하는 관측이 없습니다.".to_owned()));
            }
            let (_,short,observed,frequency,_) = FIELDS[self.active];
            let selected = self.properties[self.active].observation.as_ref().map(|detail| &detail["item"]["id"]);
            for (index,item) in page["items"].as_array().into_iter().flatten().enumerate()
            {
                let record = item["id"].clone();
                let text = observation_label(item,short,observed,frequency);
                panel = panel.child(option("catalog-material-observation",index,text,selected == Some(&record),Role::Button)
                    .on_click(cx.listener(move |view, _, window, cx| view.choose_material_observation(&record, window, cx))));
            }
        }
        panel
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

impl CatalogView
{
    /// @brief 기존 편집과 고정 카탈로그 개정을 유지한 채 해당 물성의 관측을 찾는다.
    fn search_material_observations(&mut self, window: &mut Window, next: Option<(&str,u64)>, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        let Some(ReviewEditor::Material(editor)) = &mut self.editor else
        {
            return;
        };
        let (query,offset) = next.unwrap_or_else(|| (editor.search.query.read(cx).value().trim(),0));
        let query = query.to_owned();
        let result = self.catalog.search(json!({"entity":"observations","catalog_id":editor.catalog_id,
            "query":query,"offset":offset,"limit":5}));
        match result
        {
            Ok(page) =>
            {
                editor.search.page = Some((query,page));
                self.failure = None;
            }
            Err(error) =>
            {
                editor.search.page = None;
                self.failure = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// @brief 현재 탭의 관측만 교체해 다른 물성과 사용자 입력을 보존한다.
    fn choose_material_observation(&mut self, record: &Value, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        let Some(ReviewEditor::Material(editor)) = &mut self.editor else
        {
            return;
        };
        match observation_detail(&self.catalog,&editor.catalog_id,record)
        {
            Ok(detail) =>
            {
                let property = &mut editor.properties[editor.active];
                if property.mode == Mode::Catalog && !detail["item"][FIELDS[editor.active].2].is_number()
                {
                    property.mode = Mode::Missing;
                }
                property.observation = Some(detail);
                editor.search.open = false;
                editor.search.page = None;
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        cx.notify();
    }
}

fn observation_detail(catalog: &Catalog, catalog_id: &Value, record: &Value) -> Result<Value>
{
    catalog.get(json!({"entity":"observations","catalog_id":catalog_id,"id":record,"raw_limit":1}))
}

fn observation_label(item: &Value, short: &str, observed: &str, frequency: &str) -> String
{
    let id = item["id"].as_str().unwrap_or("");
    let product = item["product"].as_str().unwrap_or("");
    let original = number_text(&item[observed]);
    let ghz = item[frequency].as_f64().map_or_else(|| "주파수 미정".to_owned(), |number| format!("{number} GHz"));
    format!("{id} · {product} · 관측 {short} {original} · {ghz}")
}

fn optional_boundary(text: &str) -> Result<Option<f64>>
{
    let text = text.trim();
    if text.is_empty()
    {
        return Ok(None);
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite() && *number > 0.)
        .map(Some).ok_or(Error::Schema("적용 대역에는 양의 유한한 Hz를 입력하십시오."))
}

fn option(id: &'static str, index: usize, name: String, selected: bool, role: Role) -> gpui::Stateful<gpui::Div>
{
    let spoken = if selected && role == Role::Button
    {
        format!("{name} 선택됨")
    }
    else
    {
        name.clone()
    };
    let caption = if selected
    {
        format!("✓ {name}")
    }
    else
    {
        name
    };
    div().id((id,index)).accessibility_id(format!("{id}-{index}")).role(role).aria_label(spoken)
        .when(role == Role::Tab, |tab| tab.aria_selected(selected))
        .tab_index(30+index as isize).border_1().border_color(rgb(0x8298aa)).px_2().py_1().rounded(px(4.))
        .bg(rgb(if selected {0xdceaf8} else {0xf8fafc})).focus(|style| style.border_color(rgb(0x125ba3))).cursor_pointer()
        .child(caption)
}

/// @brief 코어가 계산한 물성 수치, 층 연결과 출처 조건 경고를 채택 전에 보여준다.
pub(super) fn review_panel(candidate: &Value, input: &Value) -> gpui::Stateful<gpui::Div>
{
    let mut panel = div().id("catalog-material-review").accessibility_id("catalog-material-review").role(Role::Group)
        .aria_label("프로젝트 재료 후보").flex().flex_col().gap_1().child(section_title("프로젝트 재료 후보"));
    let id = &candidate["changes"]["materials"]["added"][0];
    if let Some(material) = candidate["candidate"]["materials"].as_array().into_iter().flatten().find(|material| material["id"] == *id)
    {
        let specification = &input["specification"]["materials"][0];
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
            let mut text = format!("{short} {value}");
            if let Some(record) = specification["properties"][field]["record_id"].as_str()
            {
                text.push_str(&format!(" · 관측 {record}"));
            }
            panel = panel.child(div().id(("catalog-material-candidate-property",index))
                .accessibility_id(format!("catalog-material-candidate-property-{index}")).role(Role::Label).aria_value(text.clone()).child(text));
        }
        let target = candidate["candidate_layers"].as_array().into_iter().flatten().find(|layer| layer["material_id"] == *id);
        let target = target.and_then(|layer| layer["name"].as_str()).map_or_else(
            || "층에 연결하지 않음".to_owned(),|name| format!("적용 층 {name}"));
        let min = material["validity_hz"]["min"]["value_si"].as_f64().map_or_else(|| "미정".to_owned(), |number| format!("{number} Hz"));
        let max = material["validity_hz"]["max"]["value_si"].as_f64().map_or_else(|| "미정".to_owned(), |number| format!("{number} Hz"));
        let reason = specification["validity_hz"]["reason"].as_str().unwrap_or("");
        panel = panel.child(label("catalog-material-target",target))
            .child(label("catalog-material-band",format!("상수 모델 적용 대역 하한 {min} · 상한 {max}")))
            .child(label("catalog-material-band-basis",reason.to_owned()));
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
