//! @brief 설계 검사에서 편집할 단일 수량과 그 수량이 속한 개정을 연결한다.

use super::{BOARD_LIMITS, Error, MoveReceipt, Project, RULES, Result, RuleView, Section, Uuid, Value, json, rows};

mod precision;

/// @brief 제조 규칙 전체 편집도 단일 수량을 열 때와 같은 SI 왕복 검사를 거친다.
pub(super) fn compact_manufacturing_fields(fields: &mut [Value], record: &Value)
{
    for (key, _, _, _) in RULES
    {
        precision::compact_initial(fields, &format!("{key}."), &record["rules"][key]);
    }
}

/// @brief 검사 경로가 가리키는 기존 제조 규칙 또는 기판 목표의 단일 수량이다.
#[derive(Clone, Copy)]
pub struct DesktopRuleInput
{
    section: Section,
    revision: Uuid,
    owner: Uuid,
    field: &'static str,
}

impl DesktopRuleInput
{
    /// @brief 현재 문서에서 저장된 수량을 정확히 가리키는 검사 경로만 연결한다.
    pub fn from_path(document: &Value, path: &str) -> Option<Self>
    {
        let mut parts = path.split('.');
        let collection = parts.next()?;
        let owner_key = parts.next()?;
        let group = parts.next()?;
        let field = parts.next()?;
        if parts.next().is_some()
        {
            return None;
        }
        let (section, field) = match (collection, group)
        {
            ("manufacturing_profiles", "rules") =>
                (Section::Manufacturing, RULES.iter().find(|rule| rule.0 == field)?.0),
            ("targets", "constraints") =>
                (Section::Target, BOARD_LIMITS.iter().find(|limit| limit.0 == field)?.0),
            _ => return None,
        };
        let record = rows(document.get(collection)?).iter().find(|record| record["id"] == owner_key)?;
        record.get(group)?.get(field)?.get("value_si")?;
        let revision = Uuid::parse_str(document["revision_id"].as_str()?).ok()?;
        Some(Self { section, revision, owner: Uuid::parse_str(owner_key).ok()?, field })
    }

    /// @brief 단일 수량의 원래 규칙 양식 키다.
    pub fn field(&self) -> &'static str
    {
        self.field
    }

    /// @brief 검사 행의 소유자와 고정 단위에 맞는 범위로 입력 원문을 검사한다.
    pub fn check_value(&self, entered: &str, unit: &str) -> Result<()>
    {
        match self.section
        {
            Section::Manufacturing => Project::check_desktop_manufacturing_limit(self.field, entered, unit),
            Section::Target => Project::check_desktop_board_limit(self.field, entered, unit),
            _ => Err(Error::Integrity("직접 입력할 수 없는 검사 항목입니다.")),
        }
    }

    /// @brief 이전 검사 행을 현재 개정의 입력으로 잘못 사용하지 않도록 한다.
    fn check_revision(&self, expected: Uuid) -> Result<()>
    {
        if self.revision != expected
        {
            return Err(Error::Conflict("검사 입력이 가리키는 개정이 다릅니다."));
        }
        Ok(())
    }

    /// @brief 저장된 규칙의 소유자를 편집기 선택 요청으로 변환한다.
    fn selection(&self) -> Value
    {
        let section = if self.section == Section::Manufacturing
        {
            "manufacturing_profile"
        }
        else
        {
            "target"
        };
        json!({"section":section,"record_id":(self.section == Section::Manufacturing).then_some(self.owner),
            "target_id":(self.section == Section::Target).then_some(self.owner),"parameter_id":null})
    }
}

impl Project
{
    /// @brief 검사 개정에서 지정된 단일 규칙 수량의 기존 편집 서술자를 조회한다.
    pub fn desktop_rule_quantity_fields(&self, expected: Uuid, input: DesktopRuleInput) -> Result<Vec<Value>>
    {
        input.check_revision(expected)?;
        self.check_rule_revision(expected)?;
        let document = self.read_revision(expected)?;
        let selection = input.selection();
        let view = RuleView::new(&document, &selection, input.section)?;
        let prefix = format!("{}.", input.field);
        let mut fields: Vec<_> = view.fields()?.into_iter()
            .filter(|field| field["key"].as_str().is_some_and(|key| key.starts_with(&prefix))).collect();
        if let Some(record) = view.original
        {
            let quantity = match input.section
            {
                Section::Manufacturing => &record["rules"][input.field],
                Section::Target => &record[input.field],
                _ => return Err(Error::Integrity("직접 입력할 수 없는 검사 항목입니다.")),
            };
            precision::compact_initial(&mut fields, &prefix, quantity);
        }
        Ok(fields)
    }

    /// @brief 원래 표시 단위와 명시된 변경 사유로 한 수량을 공용 규칙 편집 이력에 저장한다.
    pub fn apply_desktop_rule_value(&mut self, expected: Uuid, command: Uuid, input: DesktopRuleInput,
        value: &str, reason: &str) -> Result<MoveReceipt>
    {
        input.check_revision(expected)?;
        let field = input.field;
        let edit = json!({"selection":input.selection(),"operation":"set","reason":reason,
            "values":{format!("{field}.mode"):"value",format!("{field}.value"):value}});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.value", &edit)
    }
}
