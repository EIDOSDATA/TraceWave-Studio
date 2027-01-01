//! @brief 표면층의 선택, 개구 원문, 검토 명령과 실제 적용 ID를 관리한다.

use serde_json::{Map, Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

/// @brief 한 줄 입력기에서 개구 행 구분자를 잃지 않도록 행을 별도로 보관한다.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Fields
{
    pub values: Map<String, Value>,
    pub openings: Vec<String>,
    pub reason: String,
}

/// @brief 레코드 ID가 없으면 기존 층과 별도인 신규 초안이다.
pub(super) struct Source
{
    pub revision: Uuid,
    pub id: Option<Uuid>,
    pub report: Value,
    pub fields: Fields,
}

/// @brief 생성 미리보기 ID는 화면에서만 쓰고 적용 요청의 원본 ID는 그대로 둔다.
pub(super) struct Review
{
    revision: Uuid,
    pub(super) command: Uuid,
    input: Value,
    pub fields: Fields,
    pub report: Value,
    pub remove: bool,
}

/// @brief 조회 결과에 속한 필드 또는 레코드 목록을 순서대로 읽는다.
pub(super) fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

/// @brief 편집기의 표시 문자열을 얻는다.
pub(super) fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or_default()
}

impl Fields
{
    /// @brief 코어가 거절한 뒤 정정할 행을 찾는다. 미정인 칸은 입력 오류로 취급하지 않는다.
    pub(super) fn invalid_opening(&self) -> Option<usize>
    {
        self.openings.iter().position(|line|
        {
            let mut columns = line.split_whitespace();
            for index in 0..4
            {
                let Some(raw) = columns.next() else
                {
                    return true;
                };
                if raw != "-" && !raw.parse::<f64>().is_ok_and(|value|
                    value.is_finite() && (index < 2 || value > 0.))
                {
                    return true;
                }
            }
            columns.next().is_some() || line.contains(['\r', '\n'])
        })
    }

    /// @brief 이름·선택값은 문자열, 표시·출력·해석은 각각 독립된 부울로 읽는다.
    pub(super) fn read(report: &Value) -> Result<Self>
    {
        let mut values = Map::new();
        for field in rows(&report["fields"])
        {
            let name = field["key"].as_str().ok_or(Error::Schema("표면층 필드 이름이 없습니다."))?;
            values.insert(name.to_owned(), field["value"].clone());
        }
        let opening_text = values.remove("openings").ok_or(Error::Schema("표면층 개구 항목이 없습니다."))?;
        let openings = opening_text.as_str().ok_or(Error::Schema("표면층 개구 형식이 다릅니다."))?
            .lines().map(str::to_owned).collect();
        Ok(Self
        {
            values,
            openings,
            reason: String::new(),
        })
    }

    /// @brief 바꾼 필드만 전달한다. 숨긴 조건부 입력은 변경하거나 지우기 전에 다시 확인한다.
    pub(super) fn changes(&self, initial: &Self) -> Result<Value>
    {
        let mut changes = Map::new();
        for (key, value) in &self.values
        {
            if initial.values.get(key) == Some(value)
            {
                continue;
            }
            if key == "supply_thickness" && self.values["kind"] != "bondply"
            {
                return Err(Error::Conflict("본드플라이의 공급 두께를 수정했습니다. 공급 두께를 복원하거나 종류를 확인하십시오."));
            }
            if matches!(key.as_str(), "x" | "y" | "width" | "height") && self.values["coverage"] != "rectangle"
            {
                return Err(Error::Conflict("피복 좌표를 수정했습니다. 사각 범위에서 입력을 확인하십시오."));
            }
            changes.insert(key.clone(), value.clone());
        }
        if self.openings != initial.openings
        {
            if self.openings.iter().any(|line| line.trim().is_empty() || line.contains(['\r', '\n']))
            {
                return Err(Error::Schema("개구 한 행에 X Y 폭 길이를 입력하거나 행을 제거하십시오."));
            }
            changes.insert("openings".to_owned(), json!(self.openings.join("\n")));
        }
        Ok(Value::Object(changes))
    }
}

impl Source
{
    /// @brief 저장 개정을 바꾸지 않고 초기 목록과 명시한 ID의 편집 양식을 얻는다.
    pub(super) fn open(project: &Project, id: Option<Uuid>) -> Result<Self>
    {
        let revision = project.saved_revision();
        let report = project.desktop_physical_setup(revision, "surface", id, false)?;
        let fields = Fields::read(&report)?;
        Ok(Self
        {
            revision,
            id,
            report,
            fields,
        })
    }

    /// @brief 첫 표면층이 있으면 값을 보이고, 없으면 기본 양식을 제시한다.
    pub(super) fn first(project: &Project) -> Result<Self>
    {
        let empty = Self::open(project, None)?;
        let Some(row) = rows(&empty.report["records"]["surface"]).first() else
        {
            return Ok(empty);
        };
        let id = text(&row["id"]).parse().map_err(|_| Error::Schema("표면층 ID를 확인하십시오."))?;
        Self::open(project, Some(id))
    }

    /// @brief 조회 당시의 레코드를 유지하고 미적용 수정값을 삭제 요청에 섞지 않는다.
    pub(super) fn review(&self, project: &Project, fields: Fields, remove: bool) -> Result<Review>
    {
        let changes = fields.changes(&self.fields)?;
        let changed = changes.as_object().is_some_and(|values| !values.is_empty());
        if remove && (self.id.is_none() || changed)
        {
            return Err(Error::Conflict("기존 표면층의 수정 입력을 되돌린 뒤 삭제 사유를 입력하십시오."));
        }
        if !remove && !changed
        {
            return Err(Error::Conflict("표면층 또는 개구를 변경한 뒤 검토하십시오."));
        }
        if fields.reason.trim().is_empty()
        {
            return Err(Error::Schema("표면층 변경 사유를 입력하십시오."));
        }
        let operation = if remove
        {
            "remove"
        }
        else
        {
            "set"
        };
        let input = json!({
            "section": "surface",
            "record_id": self.id,
            "operation": operation,
            "changes": changes,
            "reason": fields.reason,
        });
        let report = project.preview_desktop_physical_setup(self.revision, &input)?;
        Ok(Review
        {
            revision: self.revision,
            command: Uuid::new_v4(),
            input,
            fields,
            report,
            remove,
        })
    }
}

impl Review
{
    /// @brief 검토한 개정과 같은 입력을 적용하고 실제 ID는 영수증에서 얻는다.
    pub(super) fn apply(&self, project: &mut Project, fields: &Fields) -> Result<MoveReceipt>
    {
        if fields != &self.fields
        {
            return Err(Error::Conflict("표면층 입력이 바뀌었습니다. 다시 검토하십시오."));
        }
        project.apply_desktop_physical_setup(self.revision, self.command, &self.input)
    }
}
