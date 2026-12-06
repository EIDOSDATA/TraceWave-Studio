//! @brief 기하의 저장 SI 값과 별개로 사용자가 선택한 길이 표시 단위를 관리한다.

use super::network_import::quantity::unit_scale;
use serde_json::{Value, json};

const EXTENSION: &str = "rfad.desktop-view";
const SCHEMA: &str = "rfad.desktop-view/0.1";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum LengthDisplayUnit
{
    #[default]
    Millimeter,
    Micrometer,
    Meter,
}

impl LengthDisplayUnit
{
    pub const CHOICES: [Self; 3] = [Self::Millimeter, Self::Micrometer, Self::Meter];

    /// @brief 공용 수량에 등록된 단위 표기를 그대로 사용한다.
    pub fn symbol(self) -> &'static str
    {
        match self
        {
            Self::Millimeter => "mm",
            Self::Micrometer => "um",
            Self::Meter => "m",
        }
    }

    /// @brief 기존 개정의 설정이 없을 때는 원래 표시 단위를 사용한다.
    pub fn from_document(document: &Value) -> Self
    {
        Self::parse(&document["extensions"][EXTENSION]).unwrap_or_default()
    }

    /// @brief 내용이 확인된 표시 전용 확장은 형상 편집과 물리 모델에 영향을 주지 않는다.
    pub(crate) fn is_view_extension(key: &str, value: &Value) -> bool
    {
        key == EXTENSION && Self::parse(value).is_some()
    }

    fn parse(preference: &Value) -> Option<Self>
    {
        if preference["schema"] != SCHEMA || preference.as_object()?.len() != 2
        {
            return None;
        }
        Self::CHOICES.into_iter().find(|unit| preference["length_display_unit"] == unit.symbol())
    }

    /// @brief 화면 숫자를 기존 평면 편집 명령이 사용하는 밀리미터로 환산한다.
    pub fn to_mm(self, value: f64) -> f64
    {
        value * self.scale_mm()
    }

    /// @brief 기존 평면 모델의 밀리미터 좌표를 표시 단위로 환산한다.
    pub fn from_mm(self, value: f64) -> f64
    {
        value / self.scale_mm()
    }

    fn scale_mm(self) -> f64
    {
        unit_scale(self.symbol(), "length").expect("지원하는 길이 단위의 배율이 필요합니다.") * 1000.0
    }

    pub(crate) fn write_preference(self, document: &mut Value)
    {
        document["extensions"][EXTENSION] = json!({"schema":SCHEMA,"length_display_unit":self.symbol()});
    }
}
