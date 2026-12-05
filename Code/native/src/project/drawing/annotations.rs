//! @brief 봉인 도면의 기준점과 참조 치수를 검토한다.

mod evaluation;
mod layout;

use crate::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) use evaluation::{Evaluation, evaluate};
pub(super) use layout::{reference_layout, hole_table_pages};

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

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DatumKind
{
    BoardOrigin,
    BoardMin,
    Hole,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Datum
{
    pub kind: DatumKind,
    pub id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModelDimension
{
    pub source_id: Uuid,
    pub key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings
{
    pub view: Value,
    pub datum: Datum,
    pub style: Style,
    pub categories: Vec<Category>,
    pub model_dimensions: Vec<ModelDimension>,
    pub hole_table: bool,
    placement: Option<Value>,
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
        let settings: Self = serde_json::from_value(raw.clone())?;
        let views = options["views"].as_array().ok_or(Error::Schema("참조 치수에 사용할 도면 뷰가 필요합니다."))?;
        if !matches!(settings.view["kind"].as_str(),Some("outline" | "layer"))
            || options["mode"] != "drawing" || options["dimensions"] != true
            || views.iter().filter(|view| *view == &settings.view).count() != 1
        {
            return Err(Error::Schema("참조 치수에는 한 번 선택한 외곽 또는 층 뷰와 치수 포함이 필요합니다."));
        }
        if raw["datum"].get("id").is_none() || matches!(settings.datum.kind,DatumKind::Hole) != settings.datum.id.is_some()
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
        for model in &settings.model_dimensions
        {
            if model.key.is_empty() || model.key.len() > 80 || !model.key.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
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
        if settings.placement.is_some() || raw.get("placement").is_some()
        {
            return Err(Error::Unsupported("종이 위 고정 배치는 별도의 참조 치수 배치가 필요합니다."));
        }
        Ok(Some(settings))
    }
}
