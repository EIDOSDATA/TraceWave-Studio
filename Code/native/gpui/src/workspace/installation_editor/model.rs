//! @brief 설치 시나리오를 활성화하지 않고 저장한 조건과 검토한 요청을 분리한다.

use serde_json::Value;
use std::collections::BTreeMap;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

/// @brief 시나리오 이름과 조건을 입력 순서로 나열한다. 이름은 필수이며 조건은 미정일 수 있다.
pub(super) const KEYS: [&str; 7] = [
    "name", "environment", "orientation", "temperature", "humidity",
    "fabrication_mounting", "measurement_calibration",
];

/// @brief 온습도 대조에서 요구하는 두 입력이다. 저장과 일반 해석의 필수 항목으로 삼지 않는다.
const CLIMATE: &[&str] = &["temperature", "humidity"];

/// @brief 입력 중인 원문과 변경 사유를 검토 이후에도 보존한다.
#[derive(Clone, Eq, PartialEq)]
pub(super) struct Fields
{
    pub values: BTreeMap<&'static str, String>,
    pub reason: String,
}

/// @brief 같은 이름의 시나리오를 UUID로 구별하고 활성 시나리오와 편집 대상을 분리한다.
pub(super) struct Source
{
    pub revision: Uuid,
    pub scenario: Uuid,
    pub choices: Vec<(Uuid, String)>,
    pub selection: Value,
    pub report: Value,
    pub fields: Fields,
}

/// @brief 미리보기와 적용에 같은 개정, 시나리오와 변경 요청을 사용한다.
pub(super) struct Review
{
    revision: Uuid,
    pub(super) command: Uuid,
    scenario: Uuid,
    changes: Value,
    pub fields: Fields,
    pub report: Value,
}

/// @brief 조건의 순서와 관계없이 이름으로 값을 찾는다.
pub(super) fn field<'a>(report: &'a Value, key: &str) -> Option<&'a Value>
{
    report["fields"].as_array()?.iter().find(|field| field["key"] == key)
}

/// @brief 값이 있는 수량은 단위와 분리한 수치만 편집기에 넣는다.
fn read_value(report: &Value, key: &str) -> Result<String>
{
    let value = if key == "name"
    {
        &report["name"]
    }
    else
    {
        let row = field(report, key).ok_or(Error::Schema("설치 조건 필드가 없습니다."))?;
        if row["value"].is_null()
        {
            return Ok(String::new());
        }
        if row["unit"].is_string()
        {
            return row["value"]["number"].as_number().map(ToString::to_string)
                .ok_or(Error::Unit("설치 조건의 수량을 확인하십시오."));
        }
        &row["value"]
    };
    value.as_str().map(|text| text.replace(['\r', '\n'], " "))
        .ok_or(Error::Schema("설치 조건의 원문을 읽을 수 없습니다."))
}

impl Fields
{
    /// @brief 저장한 입력에서 미정은 빈 편집란으로, 영은 수치 문자열로 표시한다.
    pub(super) fn read(report: &Value) -> Result<Self>
    {
        let mut values = BTreeMap::new();
        for key in KEYS
        {
            values.insert(key, read_value(report, key)?);
        }
        Ok(Self
        {
            values,
            reason: String::new(),
        })
    }
}

impl Source
{
    /// @brief 활성 환경을 우선 선택한다. 기판 단독일 때 편집할 후보를 열어도 활성화하지 않는다.
    pub(super) fn open(project: &Project, selected: Option<Uuid>) -> Result<Self>
    {
        let revision = project.saved_revision();
        let setup = project.desktop_physical_setup(revision, "scenario", selected, false)?;
        let mut choices = Vec::new();
        for row in setup["records"]["scenario"].as_array().into_iter().flatten()
        {
            let id = serde_json::from_value::<Uuid>(row["id"].clone())?;
            let name = row["name"].as_str().ok_or(Error::Schema("설치 시나리오 이름을 확인하십시오."))?;
            choices.push((id, name.to_owned()));
        }
        let active = serde_json::from_value::<Option<Uuid>>(setup["active_scenario_id"].clone())?;
        let scenario = selected.or(active).or_else(|| choices.first().map(|item| item.0))
            .ok_or(Error::Conflict("저장된 설치 시나리오가 없습니다. 설치 시나리오를 추가한 뒤 여십시오."))?;
        let report = project.desktop_installation_conditions(revision, scenario, CLIMATE)?;
        let fields = Fields::read(&report)?;
        let selection = project.desktop_scenario_selection(revision, Some(scenario))?;
        Ok(Self
        {
            revision,
            scenario,
            choices,
            selection,
            report,
            fields,
        })
    }

    /// @brief 코어에서 출처와 수량을 검증한 후보만 적용 명령으로 보관한다.
    pub(super) fn review(&self, project: &Project, fields: Fields) -> Result<Review>
    {
        let changes = fields.changes(self)?;
        let report = project.preview_desktop_installation_conditions(
            self.revision, self.scenario, &changes, &fields.reason, CLIMATE)?;
        Ok(Review
        {
            revision: self.revision,
            command: Uuid::new_v4(),
            scenario: self.scenario,
            changes,
            fields,
            report,
        })
    }
}

impl Review
{
    /// @brief 입력 표기 대신 코어의 검토 결과를 저장 당시 값과 대조해 첫 변경 칸을 찾는다.
    pub(super) fn first_change(&self, source: &Source) -> Option<&'static str>
    {
        KEYS.into_iter().find(|key| self.changed(source, key))
    }

    /// @brief 좁은 창의 검토표는 바뀐 값을 입력 순서대로 앞에 모은다.
    pub(super) fn comparison_keys(&self, source: &Source, narrow: bool) -> [&'static str; KEYS.len()]
    {
        let mut order = KEYS;
        if narrow
        {
            order.sort_by_key(|key| !self.changed(source, key));
        }
        order
    }

    /// @brief 대상과 변경값을 함께 읽는 좁은 검토표에서만 사유를 변경된 행 바로 뒤에 둔다.
    pub(super) fn reason_position(&self, source: &Source, inline: bool) -> usize
    {
        if inline
        {
            return KEYS.iter().filter(|key| self.changed(source, key)).count();
        }
        KEYS.len()
    }

    /// @brief 입력 복귀와 검토표의 순서에 같은 값 비교를 사용한다.
    fn changed(&self, source: &Source, key: &str) -> bool
    {
        if key == "name"
        {
            return self.report["name"] != source.report["name"];
        }
        let before = field(&source.report, key).map(|row| &row["value"]);
        let after = field(&self.report, key).map(|row| &row["value"]);
        before != after
    }

    /// @brief 동일 명령의 재전송은 코어가 이미 게시한 개정의 영수증으로 처리한다.
    pub(super) fn apply(&self, project: &mut Project, current: &Fields) -> Result<Uuid>
    {
        if current != &self.fields
        {
            return Err(Error::Conflict("설치 조건이 바뀌었습니다. 입력을 다시 검토하십시오."));
        }
        let receipt = project.apply_desktop_installation_conditions(
            self.revision, self.command, self.scenario, &self.changes, &self.fields.reason)?;
        Ok(receipt.new_revision)
    }
}
