//! @brief 같은 행 번호에 다른 개정이 나타날 수 있어 변경과 복사 명령의 대상을 따로 확인한다.

use super::{ClipboardItem, Uuid, Value, View, rows};

/// @brief 부모 구간과 도체, 전체 개정이 같은 행에만 명령을 적용한다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Change
{
    pub(super) index: usize,
    offset: u64,
    geometry: Uuid,
    pub(super) revision: Uuid,
}

impl Change
{
    /// @brief 누락된 개정과 도체를 현재 편집값으로 대체하지 않는다.
    pub(super) fn read(page: &Value, index: usize) -> Option<Self>
    {
        let row = rows(&page["rows"]).get(index)?;
        Some(Self
        {
            index,
            offset: page["offset"].as_u64()?,
            geometry: row["desktop"]["geometry_id"].as_str()?.parse().ok()?,
            revision: row["revision_id"].as_str()?.parse().ok()?,
        })
    }

    /// @brief 재배치된 행과 같은 구간에서 바뀐 선택도 확인한 뒤에만 변경 원문을 반환한다.
    pub(super) fn selected(self, page: &Value, selected: usize) -> Option<&Value>
    {
        if self.index != selected || Self::read(page, selected) != Some(self)
        {
            return None;
        }
        rows(&page["rows"]).get(selected)
    }
}

/// @brief 상세에 도달한 뒤 다른 행을 거쳐 같은 행으로 돌아와도 이전 복사나 복귀를 재생하지 않는다.
pub(super) struct Selection
{
    pub(super) index: usize,
    pub(super) token: Uuid,
    pub(super) copied: bool,
}

impl Selection
{
    /// @brief 새 구간과 선택은 복사 안내가 없는 상태에서 시작한다.
    pub(super) fn new(index: usize) -> Self
    {
        Self { index, token: Uuid::new_v4(), copied: false }
    }

    /// @brief 선택을 바꾸지 않는 초점 이동은 현재 복사 안내를 보존한다.
    fn select(&mut self, index: usize)
    {
        if self.index != index
        {
            *self = Self::new(index);
        }
    }

    /// @brief 전체 ID와 상세 열람 시점 모두 같은 명령에만 원본을 노출한다.
    pub(super) fn current<'a>(&self, token: Uuid, target: Change, page: &'a Value) -> Option<&'a Value>
    {
        if self.token != token
        {
            return None;
        }
        target.selected(page, self.index)
    }

    /// @brief 화면용 단축 표기와 분리해 선택한 원문만 전달한 뒤 성공 표시를 갱신한다.
    pub(super) fn copy(&mut self, token: Uuid, target: Change, page: &Value,
        write: impl FnOnce(ClipboardItem)) -> bool
    {
        let Some(raw) = self.current(token, target, page) else
        {
            return false;
        };
        let Ok(contents) = serde_json::to_string_pretty(raw) else
        {
            return false;
        };
        write(ClipboardItem::new_string(contents));
        self.copied = true;
        true
    }
}

impl View
{
    /// @brief 탭을 다시 열 때는 기존 선택만 남기고 이전 상세 명령을 폐기한다.
    pub(in crate::workspace::geometry_properties::source) fn reopen(&mut self)
    {
        self.selection = Selection::new(self.selection.index);
    }

    /// @brief 표시한 구간의 도체와 개정을 확인하고 부모 구간별로 선택을 기억한다.
    pub(super) fn choose(&mut self, change: Change) -> bool
    {
        if Change::read(&self.page, change.index) != Some(change) || self.entries.get(change.index).is_none()
        {
            return false;
        }
        self.selection.select(change.index);
        self.choices.insert(self.offset, change.revision.to_string());
        true
    }
}

#[cfg(test)]
mod tests;
