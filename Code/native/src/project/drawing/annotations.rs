//! @brief 봉인 도면의 기준점과 참조 치수를 검토한다.

mod edit;
mod evaluation;
mod layout;
mod placement;

use crate::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) use evaluation::{Evaluation, evaluate};
pub(super) use layout::{aligned_layout, hole_table_pages, reference_layout};
pub(crate) use edit::{ANNOTATION_COMMAND, ANNOTATION_EXTENSION, archive_commands};
pub(in crate::project) use edit::saved_recipe;

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub(super) enum Category
{
    Board,
    Holes,
    Arcs,
    Feeds,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Style
{
    Baseline,
    Chain,
    Ordinate,
}

impl Style
{
    pub(super) fn id(self) -> &'static str
    {
        match self
        {
            Self::Baseline => "baseline",
            Self::Chain => "chain",
            Self::Ordinate => "ordinate",
        }
    }

    pub(super) fn name(self) -> &'static str
    {
        match self
        {
            Self::Baseline => "기준선식",
            Self::Chain => "연쇄식",
            Self::Ordinate => "좌표식",
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum DatumKind
{
    BoardOrigin,
    BoardMin,
    Hole,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Datum
{
    pub kind: DatumKind,
    pub id: Option<Uuid>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct ModelDimension
{
    pub source_id: Uuid,
    pub key: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin
{
    pub view_id: String,
    pub source_id: Uuid,
    pub key: String,
    pub point_mm: [f64;2],
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Placement
{
    profile: String,
    paper: PaperSettings,
    pub pins: Vec<Pin>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PaperSettings
{
    sheet: String,
    orientation: String,
    scale: f64,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings
{
    pub view: Value,
    pub datum: Datum,
    pub style: Style,
    pub categories: Vec<Category>,
    pub model_dimensions: Vec<ModelDimension>,
    pub hole_table: bool,
    pub placement: Option<Placement>,
}

impl Settings
{
    /// @brief 저장해 둔 뷰와 원본 치수 선택을 공개 도면 옵션과 대조한다.
    pub(super) fn read(options: &Value) -> Result<Option<Self>>
    {
        let Some(raw) = options.get("annotations") else
        {
            return Ok(None);
        };
        let settings = Self::parse(raw)?;
        let views = options["views"].as_array().ok_or(Error::Schema("참조 치수에 사용할 도면 뷰가 필요합니다."))?;
        if options["mode"] != "drawing" || options["dimensions"] != true
            || views.iter().filter(|view| *view == &settings.view).count() != 1
        {
            return Err(Error::Schema("참조 치수에는 한 번 선택한 외곽 또는 층 뷰와 치수 포함이 필요합니다."));
        }
        if let Some(placement) = &settings.placement
            && (options["sheet"] != placement.paper.sheet || options["orientation"] != placement.paper.orientation
                || options["scale"].as_f64() != Some(placement.paper.scale))
        {
            return Err(Error::Schema("치수 배치의 용지, 방향과 축척은 기술 도면 설정과 같아야 합니다."));
        }
        Ok(Some(settings))
    }

    /// @brief 고정 배치에서 종이와 원래 참조 ID를 함께 검증한다.
    fn parse(raw: &Value) -> Result<Self>
    {
        let settings: Self = serde_json::from_value(raw.clone())?;
        let view = settings.view.as_object().ok_or(Error::Schema("참조 치수의 도면 뷰가 필요합니다."))?;
        let known_view = match settings.view["kind"].as_str()
        {
            Some("outline") => view.len() == 1,
            Some("layer") => view.len() == 2 && canonical_id(&settings.view["layer_id"]),
            _ => false,
        };
        if !known_view
        {
            return Err(Error::Schema("참조 치수는 기판 외곽 또는 봉인한 층 뷰를 사용합니다."));
        }
        if raw["datum"].get("id").is_none() || matches!(settings.datum.kind,DatumKind::Hole) != settings.datum.id.is_some()
            || settings.datum.id.is_some() && !canonical_id(&raw["datum"]["id"])
        {
            return Err(Error::Schema("기판 원점, 외곽 최소점 또는 봉인 홀을 기준으로 지정하십시오."));
        }
        if settings.categories.len() != settings.categories.iter().copied().collect::<BTreeSet<_>>().len()
        {
            return Err(Error::Schema("자동 치수 대상을 한 번씩 선택하십시오."));
        }
        if settings.model_dimensions.len() > 128
        {
            return Err(Error::Resource("한 뷰의 모델 치수는 최대 128개입니다."));
        }
        let mut references = BTreeSet::new();
        for (index,model) in settings.model_dimensions.iter().enumerate()
        {
            if !valid_key(&model.key) || !canonical_id(&raw["model_dimensions"][index]["source_id"])
            {
                return Err(Error::Schema("모델 치수의 원래 키가 유효하지 않습니다."));
            }
            if !references.insert((model.source_id,model.key.as_str()))
            {
                return Err(Error::Conflict("같은 모델 치수를 중복 선택했습니다."));
            }
        }
        if settings.categories.is_empty() && settings.model_dimensions.is_empty() && !settings.hole_table
        {
            return Err(Error::Schema("자동 치수, 모델 치수 또는 홀 표를 선택하십시오."));
        }
        if let Some(placement) = &settings.placement
        {
            placement.check(&raw["placement"])?;
        }
        else if raw.get("placement").is_some()
        {
            return Err(Error::Schema("종이 위 고정 배치의 설정 객체가 필요합니다."));
        }
        Ok(settings)
    }
}

impl Placement
{
    fn check(&self, raw: &Value) -> Result<()>
    {
        if self.profile != "rfad.drawing-placement/0.1"
        {
            return Err(Error::Version("지원하지 않는 도면의 고정 배치 버전입니다."));
        }
        if !matches!(self.paper.sheet.as_str(),"A4" | "A3") || !matches!(self.paper.orientation.as_str(),"portrait" | "landscape")
            || !(0.01..=100.0).contains(&self.paper.scale)
        {
            return Err(Error::Schema("치수 배치의 용지, 방향과 축척이 유효하지 않습니다."));
        }
        if self.pins.len() > 256
        {
            return Err(Error::Resource("수동 고정 위치는 최대 256개입니다."));
        }
        let mut seen = BTreeSet::new();
        for (index,pin) in self.pins.iter().enumerate()
        {
            let source = &raw["pins"][index];
            if pin.view_id != "outline" && !canonical_id(&source["view_id"])
                || !canonical_id(&source["source_id"]) || !valid_key(&pin.key)
                || pin.point_mm.iter().any(|value| !(0.0..=420.0).contains(value))
            {
                return Err(Error::Schema("배치의 원래 뷰, 치수 키 또는 종이 좌표가 유효하지 않습니다."));
            }
            if !seen.insert((pin.view_id.as_str(),pin.source_id,pin.key.as_str()))
            {
                return Err(Error::Conflict("같은 뷰에서 원래 치수에 고정 위치를 두 번 지정했습니다."));
            }
        }
        Ok(())
    }
}

fn valid_key(key: &str) -> bool
{
    (1..=80).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn canonical_id(value: &Value) -> bool
{
    value.as_str().is_some_and(|text| Uuid::parse_str(text).is_ok_and(|id| id.to_string() == text))
}
