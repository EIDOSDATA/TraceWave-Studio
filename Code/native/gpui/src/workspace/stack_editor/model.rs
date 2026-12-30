//! @brief 기본 적층의 원본, 사용자가 입력한 값과 검토한 명령을 분리한다.

use serde_json::{Map, Value, json};
use std::collections::HashMap;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

/// @brief 총두께의 범위 선택과 입력란에 표시하는 원문이다.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Fields
{
    pub nominal: String,
    pub scope: String,
    pub reason: String,
}

/// @brief 개정에 속한 물리 구성과 재료 이름이다.
pub(super) struct Source
{
    pub revision: Uuid,
    pub report: Value,
    pub fields: Fields,
    pub materials: HashMap<String, String>,
}

/// @brief 개정, 검토 입력 및 명령 ID를 한 쌍으로 유지해 재전송 시 같은 영수증을 받는다.
pub(super) struct Review
{
    revision: Uuid,
    pub(super) command: Uuid,
    input: Value,
    pub fields: Fields,
    pub report: Value,
}

impl Fields
{
    /// @brief 미정과 값이 있는 항목을 구분하고 이름으로 필드를 찾는다.
    pub(super) fn read(report: &Value) -> Result<Self>
    {
        let value = |key: &str|
        {
            rows(&report["fields"]).iter().find(|field| field["key"] == key)
                .and_then(|field| field["value"].as_str())
                .map(str::to_owned)
                .ok_or(Error::Schema("적층 편집 필드를 읽을 수 없습니다."))
        };
        Ok(Self
        {
            nominal: value("nominal")?,
            scope: value("scope")?,
            reason: String::new(),
        })
    }

    /// @brief 입력이 달라진 경우에만 코어가 요구하는 변경 사유 칸으로 안내한다.
    pub(super) fn needs_reason(&self, original: &Self) -> bool
    {
        (self.nominal != original.nominal || self.scope != original.scope)
            && (self.reason.trim().is_empty() || self.reason.contains('\0') || self.reason.chars().count() > 512)
    }

    /// @brief 입력을 그대로 둔 수량은 전송하지 않아 매개변수 참조와 출처를 보존한다.
    pub(super) fn changes(&self, original: &Self) -> Result<Value>
    {
        let mut changes = Map::new();
        if self.nominal != original.nominal
        {
            changes.insert("nominal".to_owned(), json!(self.nominal));
        }
        if self.scope != original.scope
        {
            changes.insert("scope".to_owned(), json!(self.scope));
        }
        if changes.is_empty()
        {
            return Err(Error::Conflict("명목 총두께 또는 총두께 범위를 변경하십시오."));
        }
        if self.reason.trim().is_empty()
        {
            return Err(Error::Schema("변경 사유를 입력하십시오."));
        }
        Ok(Value::Object(changes))
    }
}

impl Source
{
    /// @brief 한 저장 개정에서 적층, 재료 및 편집 초기값을 함께 읽는다.
    pub(super) fn open(project: &Project) -> Result<Self>
    {
        let revision = project.saved_revision();
        let report = project.desktop_physical_setup(revision, "stack", None, false)?;
        let fields = Fields::read(&report)?;
        let document = project.read_revision(revision)?;
        let materials = rows(&document["materials"]).iter().filter_map(|item|
        {
            Some((item["id"].as_str()?.to_owned(), item["name"].as_str()?.to_owned()))
        }).collect();
        Ok(Self
        {
            revision,
            report,
            fields,
            materials,
        })
    }

    /// @brief 명목값을 층에 배분하지 않고 코어에서 단면과 차이를 다시 계산한다.
    pub(super) fn review(&self, project: &Project, fields: Fields) -> Result<Review>
    {
        let changes = fields.changes(&self.fields)?;
        let report = project.preview_desktop_stack(self.revision, &changes, &fields.reason)?;
        let input = json!({
            "section": "stack",
            "record_id": null,
            "operation": "set",
            "changes": changes,
            "reason": fields.reason,
        });
        Ok(Review
        {
            revision: self.revision,
            command: Uuid::new_v4(),
            input,
            fields,
            report,
        })
    }
}

impl Review
{
    /// @brief 미리 본 입력과 일치하는 요청만 적용한다. 저장은 사용자가 별도로 실행한다.
    pub(super) fn apply(&self, project: &mut Project, current: &Fields) -> Result<Uuid>
    {
        if current != &self.fields
        {
            return Err(Error::Conflict("입력이 변경됐습니다. 단면과 변경 내용을 다시 검토하십시오."));
        }
        let receipt = project.apply_desktop_physical_setup(self.revision, self.command, &self.input)?;
        Ok(receipt.new_revision)
    }
}

/// @brief 선택 항목이 없는 목록을 빈 배열로 읽는다.
pub(super) fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}
