//! @brief 격자 연구의 포트, 방사 및 독립 손실 기준과 출처를 고정한다.

use super::{Field, Workspace, control, label, numeric_text, output_number, section_title, table_with_spans};
use gpui::{Context, Div, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

struct Entry
{
    key: &'static str,
    title: &'static str,
    path: &'static str,
}

const PORT: [Entry; 3] = [
    Entry { key:"minimum_levels", title:"포트 판정 최소 수준", path:"port_profile.minimum_levels" },
    Entry { key:"max_s11_complex_delta", title:"복소 S11 차이 한도", path:"port_profile.max_s11_complex_delta" },
    Entry { key:"max_resonance_relative_shift", title:"공진의 상대 이동 한도", path:"port_profile.max_resonance_relative_shift" },
];
const RADIATION: [Entry; 10] = [
    Entry { key:"minimum_levels", title:"방사 판정 최소 수준", path:"radiation_profile.minimum_levels" },
    Entry { key:"max_pattern_delta", title:"정규 방사 패턴 차이 한도", path:"radiation_profile.max_pattern_delta" },
    Entry { key:"max_radiated_relative_delta", title:"방사 전력 상대 변화 한도", path:"radiation_profile.max_radiated_relative_delta" },
    Entry { key:"max_directivity_delta_db", title:"지향성 차이 한도 (dB)", path:"radiation_profile.max_directivity_delta_db" },
    Entry { key:"max_gain_delta_db", title:"이득 차이 한도 (dB)", path:"radiation_profile.max_gain_delta_db" },
    Entry { key:"max_efficiency_delta", title:"효율 차이 한도", path:"radiation_profile.max_efficiency_delta" },
    Entry { key:"max_s11_complex_delta", title:"방사 비교의 복소 S11 차이 한도", path:"radiation_profile.max_s11_complex_delta" },
    Entry { key:"max_sphere_relative_error", title:"구면 적분 상대 오차 한도", path:"radiation_profile.max_sphere_relative_error" },
    Entry { key:"max_passivity_excess", title:"수동성 초과 허용값", path:"radiation_profile.max_passivity_excess" },
    Entry { key:"max_port_balance_relative_error", title:"포트 수지 상대 잔차 한도", path:"radiation_profile.max_port_balance_relative_error" },
];
const LOSS: [Entry; 3] = [
    Entry { key:"minimum_levels", title:"독립 손실 판정 최소 수준", path:"loss_profile.minimum_levels" },
    Entry { key:"max_relative_delta", title:"인접 독립 손실의 상대 변화 한도", path:"loss_profile.max_relative_delta" },
    Entry { key:"absolute_fraction_floor", title:"작은 손실의 수용 전력 비율 바닥", path:"loss_profile.absolute_fraction_floor" },
];

struct ProfileFields
{
    entries: &'static [Entry],
    fields: Vec<Field>,
    prior: Value,
    edited_id: Uuid,
}

impl ProfileFields
{
    fn new(entries: &'static [Entry], source: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let fields = entries.iter().enumerate().map(|(index, entry)| {
            Field::new(format!("grid-study-criteria-{}", entry.path.replace('.', "-")), entry.title.into(),
                numeric_text(&source[entry.key]), 46 + index as isize, scroll, window, cx)
        }).collect();
        Self { entries, fields, prior:source.clone(), edited_id:Uuid::new_v4() }
    }

    fn render(&self) -> Div
    {
        div().grid().grid_cols(2).gap_2().children(self.fields.iter().map(Field::render))
    }

    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut profile = self.prior.clone();
        for (entry, field) in self.entries.iter().zip(&self.fields)
        {
            let raw = field.entered(cx)?;
            profile[entry.key] = if entry.key == "minimum_levels"
            {
                let count = raw.trim().parse::<u64>().map_err(|_| Error::FieldContext {
                    cause:Box::new(Error::Unit("최소 수준의 개수는 정수로 입력하십시오.")), path:entry.path,
                })?;
                json!(count)
            }
            else
            {
                output_number(raw, entry.path)?
            };
        }
        if profile != self.prior
        {
            profile["id"] = json!(self.edited_id);
        }
        Ok(profile)
    }
}

pub(super) struct StudyCriteria
{
    profiles: [ProfileFields; 3],
    selected: Option<usize>,
}

impl StudyCriteria
{
    pub(super) fn new(specification: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let profiles = [ProfileFields::new(&PORT, &specification["port_profile"], scroll, window, cx),
            ProfileFields::new(&RADIATION, &specification["radiation_profile"], scroll, window, cx),
            ProfileFields::new(&LOSS, &specification["loss_profile"], scroll, window, cx)];
        Self { profiles, selected:None }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let cell = |profile: usize, field: usize| self.profiles[profile].fields[field].input.read(cx).value().to_owned();
        let data = [
            ("port", "포트", "복소 S11 차이", cell(0,0), cell(0,1), "인접 격자와 주파수 표본"),
            ("radiation", "방사", "정규 패턴 차이", cell(1,0), cell(1,1), "동일한 폐곡면과 각도"),
            ("loss", "독립 손실", "인접 상대 변화", cell(2,0), cell(2,1), "보존 기준 · 네이티브 적분 미지원"),
            ("loss-floor", "작은 손실", "수용 전력 비율 바닥", cell(2,0), cell(2,2), "작은 분모에서 상대 변화 구분"),
        ].into_iter().map(|(id, target, kind, minimum, limit, scope)| (format!("grid-study-criterion-{id}"),
            vec![target.to_owned(), kind.to_owned(), minimum, limit, scope.to_owned()])).collect();
        div().flex().flex_col().gap_2().child(section_title("실행 전 판정 기준"))
            .child(table_with_spans("grid-study-criteria-overview", "초기 연구 판정 기준",
                &["대상", "기준 종류", "최소 수준", "한계", "범위"], &[2, 3, 2, 2, 4], data))
            .child(div().flex().gap_2().children([
                ("grid-study-port-criteria", "포트 기준 편집"),
                ("grid-study-radiation-criteria", "방사 기준 편집"),
                ("grid-study-loss-criteria", "손실 기준 편집"),
            ].into_iter().enumerate().map(|(index, (id, title))| {
                let open = self.selected == Some(index);
                control(id, title, 42 + index as isize).aria_expanded(open)
                    .when(open, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| view.open_study_criterion(index, window, cx)))
            })))
            .when_some(self.selected, |pane, index| {
                pane.child(label("grid-study-criteria-fraction-help", "비율 0.02는 2%입니다.".to_owned()))
                    .child(self.profiles[index].render())
            })
    }

    pub(super) fn apply_to(&self, specification: &mut Value, cx: &Context<Workspace>) -> Result<()>
    {
        for (name, profile) in ["port_profile", "radiation_profile", "loss_profile"].into_iter().zip(&self.profiles)
        {
            specification[name] = profile.values(cx)?;
        }
        Ok(())
    }

    /// @brief 다른 기준 묶음으로 이동한 뒤에도 변경한 기준값을 찾는다.
    pub(super) fn changed(&self, cx: &Context<Workspace>) -> bool
    {
        self.profiles.iter().flat_map(|profile| &profile.fields).any(|field| field.changed(cx))
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.profiles.iter().flat_map(|profile| &profile.fields).any(|field| field.entered(cx).is_err())
    }

    pub(super) fn focus_error(&mut self, path: &str, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        for (index, profile) in self.profiles.iter().enumerate()
        {
            if let Some(field) = profile.entries.iter().position(|entry| entry.path == path)
            {
                self.selected = Some(index);
                profile.fields[field].focus(window, cx);
                return true;
            }
        }
        false
    }
}

impl Workspace
{
    fn open_study_criterion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = &mut self.grid_study
        {
            let criteria = &mut study.criteria;
            if criteria.selected == Some(index)
            {
                criteria.selected = None;
            }
            else
            {
                criteria.selected = Some(index);
                criteria.profiles[index].fields[0].focus(window, cx);
            }
            cx.notify();
        }
    }
}
