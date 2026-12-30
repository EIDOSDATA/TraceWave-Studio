//! @brief 원문 관측과 사용자 수치를 구분해 기존 PCB에 새 상수 재료 후보를 만든다.

use super::{CatalogView, ReviewEditor};
use crate::note::Note;
use crate::workspace::{control, label};
use crate::scroll_target::Target;
use gpui::{App, Context, Entity, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Catalog, Result};
use uuid::Uuid;

mod form;
mod input;
mod summary;
mod validation;

use input::Entry;
use validation::Field;

pub(super) use summary::review_panel;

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
    value: Entry,
    reason: Entry,
    observation: Option<Value>,
}

struct ModelBand
{
    min: Entry,
    max: Entry,
    reason: Entry,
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
    name: Entry,
    properties: [PropertyInput; 3],
    band: ModelBand,
    search: ObservationSearch,
    active: usize,
    tab_id: Uuid,
    invalid: Option<Field>,
    review: Target,
    cancel: Target,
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
            let value = property.value.note.read(cx).value();
            let reason = property.reason.note.read(cx).value();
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
                property.value.note.update(cx, |input, cx| input.replace_value(value, cx));
                property.reason.note.update(cx, |input, cx| input.replace_value(reason, cx));
            }
        }
    }

    /// @brief 물성 탭과 관측 원문을 바꿀 때 모든 사용자 입력의 조합 상태를 살핀다.
    pub(super) fn inputs(&self) -> Vec<&Entity<Note>>
    {
        let mut inputs = vec![&self.name.note, &self.band.min.note, &self.band.max.note, &self.band.reason.note, &self.search.query];
        for property in &self.properties
        {
            inputs.extend([&property.value.note, &property.reason.note]);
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
        let name = cx.new(|cx| Note::new("catalog-material-name","새 재료 이름",cx).with_tab_index(22).with_value(initial_name));
        let mut properties = FIELDS.map(|(key, _, _, _, name)|
        {
            let previous = &material["properties"][key];
            let mode = match previous["mode"].as_str()
            {
                Some("catalog") => Mode::Catalog,
                Some("user") => Mode::User,
                _ => Mode::Missing,
            };
            let number = previous["value"].as_f64().map(|number| number.to_string()).unwrap_or_default();
            let why = previous["reason"].as_str().filter(|_| mode == Mode::User).unwrap_or_default().to_owned();
            let value = cx.new(|cx| Note::new(format!("catalog-material-{key}-value"),name,cx).with_tab_index(33).with_value(number));
            let reason = cx.new(|cx| Note::new(format!("catalog-material-{key}-reason"),"사용자 값 근거",cx).with_tab_index(34).with_value(why));
            let value = Entry::new(value, window, cx);
            let reason = Entry::new(reason, window, cx);
            PropertyInput { mode, value, reason, observation: None }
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
        let min = cx.new(|cx| Note::new("catalog-material-band-min", "적용 대역 하한 Hz", cx)
            .with_tab_index(33).with_value(band_edge(&validity["min"])));
        let max = cx.new(|cx| Note::new("catalog-material-band-max", "적용 대역 상한 Hz", cx)
            .with_tab_index(34).with_value(band_edge(&validity["max"])));
        let reason = cx.new(|cx| Note::new("catalog-material-band-reason", "적용 대역 근거", cx)
            .with_tab_index(35).with_value(prior_reason));
        let band = ModelBand {
            min: Entry::new(min, window, cx),
            max: Entry::new(max, window, cx),
            reason: Entry::new(reason, window, cx),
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
        let name = Entry::new(name, window, cx);
        let last = 45 + layers.len() as isize;
        let review = Target::new(cx.focus_handle().tab_index(last).tab_stop(true), window, cx);
        let cancel = Target::new(cx.focus_handle().tab_index(last + 1).tab_stop(true), window, cx);
        Ok(Self {
            catalog_id, expected_revision, selection_id, name, properties, band, search, active: 0, tab_id: Uuid::new_v4(),
            invalid: None, review, cancel, layer, layers,
        })
    }

    /// @brief 같은 위치에 다시 표시되는 관측값 단추는 현재 물성과 원문에서만 유효하다.
    fn select_tab(&mut self, index: usize)
    {
        self.active = index;
        self.tab_id = Uuid::new_v4();
        self.search.open = false;
        self.search.page = None;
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
                editor.select_tab(editor.active);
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
    let first = match id
    {
        "catalog-material-property" => 23,
        "catalog-material-observation" => 41,
        _ => 30,
    };
    div().id((id,index)).accessibility_id(format!("{id}-{index}")).role(role).aria_label(spoken)
        .when(role == Role::Tab, |tab| tab.aria_selected(selected))
        .tab_index(first + index as isize).border_1().border_color(rgb(0x8298aa)).px_2().py_1().rounded(px(4.))
        .bg(rgb(if selected {0xdceaf8} else {0xf8fafc})).focus(|style| style.underline().border_color(rgb(0x125ba3))).cursor_pointer()
        .child(caption)
}

fn number_text(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(),|number| number.to_string())
}
