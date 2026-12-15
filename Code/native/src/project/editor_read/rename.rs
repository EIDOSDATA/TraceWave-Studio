//! @brief 기존 객체의 이름 변경 대상과 단일 편집 요청을 관리한다.

use super::{Error, MoveReceipt, Project, Result, Uuid, Value, View, json};

mod check;
pub use check::DesktopNameCheck;

#[cfg(test)]
mod tests;

/// @brief 이름 변경 목록과 조회 및 적용에서 같은 종류의 기존 객체만 허용한다.
fn supports_name(kind: &str) -> bool
{
    matches!(kind, "project" | "board" | "geometry" | "parameter" | "layer" | "material" | "net" | "port")
}

/// @brief 공용 편집기의 새 객체 생성과 읽기 전용 PCB 항목을 이름 변경에서 제외한다.
fn require_existing_kind(kind: &str) -> Result<()>
{
    if !supports_name(kind)
    {
        return Err(Error::Conflict("기존 편집 객체의 이름만 변경할 수 있습니다.").at_field("selection"));
    }
    Ok(())
}

impl Project
{
    /// @brief 공용 속성 계약에서 이름을 편집할 수 있는 객체의 종류와 기존 식별자를 읽는다.
    pub fn desktop_rename_items(&self, expected: Uuid) -> Result<Vec<Value>>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        Ok(view.items().into_iter()
            .filter(|item| item["kind"].as_str().is_some_and(supports_name))
            .collect())
    }

    /// @brief 선택한 객체의 안정 식별자와 원래 표시 이름을 같은 개정에서 읽는다.
    pub fn desktop_rename_target(&self, expected: Uuid, kind: &str, id: Option<Uuid>) -> Result<Value>
    {
        Ok(self.rename_candidates(expected, kind, id)?.0)
    }

    /// @brief 편집 대상과 이름 중복 검사를 같은 개정에서 한 번만 준비한다.
    pub fn desktop_rename_input(&self, expected: Uuid, kind: &str, id: Option<Uuid>) -> Result<(Value, DesktopNameCheck)>
    {
        let (target, others) = self.rename_candidates(expected, kind, id)?;
        let check = DesktopNameCheck::new(&target, others);
        Ok((target, check))
    }

    /// @brief 조회한 객체와 나머지 목록을 분리해 자기 이름을 중복으로 검사하지 않는다.
    fn rename_candidates(&self, expected: Uuid, kind: &str, id: Option<Uuid>) -> Result<(Value, Vec<Value>)>
    {
        self.check_editor_revision(expected)?;
        require_existing_kind(kind)?;
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        if kind == "board" && id.is_none() && !document["board"].is_null()
        {
            return Ok((view.item(kind, "board", &document["board"]), Vec::new()));
        }
        let identity = id.ok_or(Error::Conflict("이름을 변경할 객체를 선택하십시오."))?.to_string();
        let mut items = view.items();
        let index = items.iter().position(|item| item["kind"] == kind && item["id"] == identity)
            .ok_or(Error::Conflict("이름을 변경할 객체가 현재 개정에 없습니다."))?;
        if !view.fields(kind, &identity)?.iter().any(|field| field["key"] == "name" && field["readonly"] == false)
        {
            return Err(Error::Conflict("이 객체는 이름을 편집할 수 없습니다."));
        }
        Ok((items.swap_remove(index), items))
    }

    /// @brief 생성 요청을 차단한 뒤 공용 편집기의 재전송 확인과 개정 검사를 순서대로 실행한다.
    pub fn apply_desktop_object_name(&mut self, expected: Uuid, command: Uuid, kind: &str, id: Uuid, name: &str)
        -> Result<MoveReceipt>
    {
        require_existing_kind(kind)?;
        self.apply_desktop_properties(expected, command, b"desktop.object.name",
            &json!({"kind":kind,"id":id}), &json!({"name":name}))
    }
}
