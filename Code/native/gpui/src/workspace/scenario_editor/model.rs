//! @brief 활성 환경, 선택 후보와 검토 명령을 구분하고 같은 저장 개정으로 비교한다.

use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

/// @brief 기준 PCB는 ID가 없고 이름이 같은 설치 시나리오는 ID로 구분한다.
pub(super) struct Choice
{
    pub id: Option<Uuid>,
    pub name: String,
    repeated: bool,
}

impl Choice
{
    /// @brief 속성·검토·접근성 정보는 설치 시나리오의 이름과 전체 식별자를 함께 제공한다.
    pub(super) fn description(&self) -> String
    {
        match self.id
        {
            Some(id) => format!("{} · {id}", self.name),
            None => self.name.clone(),
        }
    }

    /// @brief 동명 후보의 긴 ID는 별도 줄에 표시해 좁은 창에서 선택 상태가 갈라지지 않게 한다.
    pub(super) fn list_caption(&self, state: &str) -> String
    {
        let caption = format!("{} · {state}", self.name);
        if self.repeated && let Some(id) = self.id
        {
            return format!("{caption}\n{id}");
        }
        caption
    }
}

/// @brief 선택은 현재 개정이나 실제 활성 환경을 바꾸지 않는 조회다.
pub(super) struct Selection
{
    pub(super) request: Uuid,
    pub id: Option<Uuid>,
    pub report: Value,
    pub conditions: Option<Value>,
}

impl Selection
{
    /// @brief 편집·검토·닫기 확인을 오갈 때 이전 화면의 단추만 만료한다. 검토한 코어 명령은 그대로 둔다.
    pub(super) fn expire_controls(&mut self)
    {
        self.request = Uuid::new_v4();
    }

    /// @brief 후보를 바꿔도 활성 환경과 설치 조건이 저절로 바뀌지 않음을 고정 영역에 알린다.
    pub(super) fn selection_status(&self) -> String
    {
        match self.conditions.as_ref().and_then(|row| row["missing"].as_array())
        {
            Some(missing) if !missing.is_empty() =>
            {
                format!("선택한 후보의 설치 조건 {}개가 미정입니다. 활성 환경은 그대로입니다.", missing.len())
            }
            _ => "후보 선택으로는 활성 환경이 바뀌지 않습니다.".to_owned(),
        }
    }
}

/// @brief 저장 당시 활성 환경과 해석 조건 및 출처를 고정한다.
pub(super) struct Baseline
{
    pub revision: Uuid,
    pub choices: Vec<Choice>,
    pub active: Option<Uuid>,
    pub history: Result<Value>,
}

/// @brief 후보를 검토한 명령과 사유를 변경 없이 적용 단계로 넘긴다.
pub(super) struct Review
{
    revision: Uuid,
    command: Uuid,
    input: Value,
    pub selected: Option<Uuid>,
}

impl Baseline
{
    /// @brief 서버가 제공한 기준 PCB와 설치 환경 선택지를 순서대로 읽는다.
    pub(super) fn read(project: &Project) -> Result<Self>
    {
        let revision = project.saved_revision();
        let report = project.desktop_physical_setup(revision, "activation", None, false)?;
        let field = report["fields"].as_array().into_iter().flatten()
            .find(|field| field["key"] == "active_scenario_id")
            .ok_or(Error::Schema("활성 설치 환경 선택지가 없습니다."))?;
        let mut choices = Vec::new();
        let mut names = std::collections::HashMap::new();
        for item in field["choices"].as_array().into_iter().flatten()
        {
            let name = item["label"].as_str().ok_or(Error::Schema("설치 환경 이름이 없습니다."))?;
            let id = match item["value"].as_str()
            {
                Some("") => None,
                Some(value) => Some(value.parse().map_err(|_| Error::Schema("설치 환경 ID가 잘못됐습니다."))?),
                None => return Err(Error::Schema("설치 환경 선택값이 없습니다.")),
            };
            *names.entry(name).or_insert(0_usize) += 1;
            choices.push(Choice
            {
                id,
                name: name.to_owned(),
                repeated: false,
            });
        }
        for item in &mut choices
        {
            item.repeated = names[item.name.as_str()] > 1;
        }
        let active = choices.iter().find(|item| report["active_scenario_id"] == json!(item.id))
            .ok_or(Error::Schema("저장한 활성 설치 환경을 목록에서 찾을 수 없습니다."))?.id;
        Ok(Self
        {
            revision,
            choices,
            active,
            history: project.desktop_saved_solver_conditions(revision),
        })
    }

    /// @brief 표시 이름과 안정 ID를 함께 사용한다.
    pub(super) fn describe(&self, id: Option<Uuid>) -> String
    {
        let Some(choice) = self.choices.iter().find(|choice| choice.id == id) else
        {
            return "목록에서 찾을 수 없음".to_owned();
        };
        choice.description()
    }

    /// @brief 선택 후보의 설치 조건과 물체를 같은 개정에서 조회한다.
    pub(super) fn select(&self, project: &Project, id: Option<Uuid>) -> Result<Selection>
    {
        let report = project.desktop_scenario_selection(self.revision, id)?;
        let conditions = id.map(|id| project.desktop_installation_conditions(self.revision, id, &[])).transpose()?;
        Ok(Selection
        {
            request: Uuid::new_v4(),
            id,
            report,
            conditions,
        })
    }

    /// @brief 검토 응답의 활성 ID와 해석 제외 항목을 선택 시 보여 준 내역과 대조한다.
    pub(super) fn review(&self, project: &Project, selected: &Selection, reason: &str) -> Result<Review>
    {
        if self.active == selected.id
        {
            return Err(Error::Conflict("현재 활성 환경과 다른 후보를 선택하십시오."));
        }
        if reason.trim().is_empty()
        {
            return Err(Error::Schema("시나리오 전환 사유를 입력하십시오."));
        }
        let input = json!({
            "section": "activation",
            "record_id": null,
            "operation": "set",
            "changes": {"active_scenario_id": selected.id.map(|id| id.to_string()).unwrap_or_default()},
            "reason": reason,
        });
        let report = project.preview_desktop_physical_setup(self.revision, &input)?;
        if report["active_scenario_id"] != json!(selected.id) || report["em_status"] != selected.report["em_status"]
        {
            return Err(Error::Conflict("선택한 설치 환경과 검토 결과가 다릅니다. 다시 선택하십시오."));
        }
        Ok(Review
        {
            revision: self.revision,
            command: Uuid::new_v4(),
            input,
            selected: selected.id,
        })
    }
}

impl Review
{
    /// @brief 검토한 명령만 적용한다. 같은 ID와 입력의 재전송은 기존 영수증을 받는다.
    pub(super) fn apply(&self, project: &mut Project, selected: Option<Uuid>, reason: &str) -> Result<Uuid>
    {
        if self.selected != selected || self.input["reason"] != reason
        {
            return Err(Error::Conflict("선택 또는 전환 사유가 변경됐습니다. 다시 검토하십시오."));
        }
        let receipt = project.apply_desktop_physical_setup(self.revision, self.command, &self.input)?;
        Ok(receipt.new_revision)
    }
}
