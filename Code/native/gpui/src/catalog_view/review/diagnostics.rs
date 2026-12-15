//! @brief 코어 진단의 개체 ID와 필드를 검토 후보 안에서 찾아 해당 층과 입력을 안내한다.

use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field
{
    Thickness,
    Material,
}

impl Field
{
    /// @brief 입력값을 추정하지 않고 사용자가 직접 지정할 항목을 표시한다.
    pub(super) fn name(self) -> &'static str
    {
        match self
        {
            Self::Thickness => "두께",
            Self::Material => "재료",
        }
    }
}

pub(super) struct Diagnostic
{
    pub(super) text: String,
    edit: Option<(usize, Field)>,
}

impl Diagnostic
{
    /// @brief 좌표의 일부 또는 다른 개체의 이름이 같더라도 완전히 일치하는 경로에만 편집을 연결한다.
    pub(super) fn read(candidate: &Value, purpose: &str, issue: &Value) -> Self
    {
        let path = issue["details"]["field_path"].as_str()
            .or_else(|| issue["field_paths"][0].as_str()).unwrap_or_default();
        let message = issue["message_ko"].as_str().unwrap_or("입력 조건을 확인하세요.");
        let message = crate::core_display::message(message);
        let parts = path.split('.').collect::<Vec<_>>();
        let mut edit = None;
        let target = match parts.as_slice()
        {
            ["stackup", id, field] =>
            {
                if let Some((index, layer)) = unique(&candidate["candidate_layers"], id)
                {
                    let name = layer["name"].as_str().unwrap_or("층");
                    let label = match *field
                    {
                        "material_id" =>
                        {
                            edit = Some((index, Field::Material));
                            "재료"
                        }
                        "thickness" =>
                        {
                            edit = Some((index, Field::Thickness));
                            "두께"
                        }
                        "z_min" => "시작 높이",
                        _ => "입력",
                    };
                    format!("{name} {label}")
                }
                else
                {
                    "적층".to_owned()
                }
            }
            ["materials", id, field, ..] | ["ports", id, field, ..] =>
            {
                let (collection, default) = if parts[0] == "materials"
                {
                    ("materials", "재료")
                }
                else
                {
                    ("ports", "급전")
                };
                let name = unique(&candidate["candidate"][collection], id)
                    .and_then(|(_, item)| item["name"].as_str()).unwrap_or(default);
                let field = match *field
                {
                    "validity_hz" => "적용 대역",
                    "epsilon_r" => "비유전율",
                    "tan_delta" => "손실 탄젠트",
                    "conductivity" => "전도도",
                    "resistance" => "저항",
                    "excitation_box" => "급전 좌표",
                    _ => "입력",
                };
                format!("{name} {field}")
            }
            ["ports", ..] => "급전".to_owned(),
            ["geometry", ..] => "도체 형상".to_owned(),
            ["board", ..] => "기판".to_owned(),
            ["stackup", ..] => "적층".to_owned(),
            _ => "입력".to_owned(),
        };
        Self { text: format!("{purpose} · {target} · {message}"), edit }
    }

    /// @brief 코어가 지목한 필드와 같은 종류의 편집에서만 행 번호를 돌려준다.
    pub(super) fn layer_for(&self, requested: Field) -> Option<usize>
    {
        let (index, field) = self.edit?;
        (field == requested).then_some(index)
    }
}

/// @brief 대응된 재료의 이름을 같은 후보에서만 조회한다. 기존 프로젝트 목록의 순서를 쓰지 않는다.
pub(super) fn material_name<'a>(candidate: &'a Value, layer: &Value) -> Option<&'a str>
{
    let id = layer["material_id"].as_str()?;
    let (_, material) = unique(&candidate["candidate"]["materials"], id)?;
    material["name"].as_str().filter(|name| !name.trim().is_empty())
}

/// @brief 같은 후보에서 정규 UUID가 유일한 경우에만 표시 이름과 편집 위치를 사용한다.
fn unique<'a>(items: &'a Value, id: &str) -> Option<(usize, &'a Value)>
{
    if Uuid::parse_str(id).ok()?.to_string() != id
    {
        return None;
    }
    let mut matches = items.as_array()?.iter().enumerate().filter(|(_, item)| item["id"] == id);
    let found = matches.next()?;
    matches.next().is_none().then_some(found)
}
