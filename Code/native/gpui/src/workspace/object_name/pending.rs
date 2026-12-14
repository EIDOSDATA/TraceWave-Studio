//! @brief 적용한 이름의 저장 전후 개정과 객체를 연결해 편집기를 닫은 뒤에도 같은 변경을 확인한다.

use crate::workspace::input_review::Comparison;
use uuid::Uuid;

/// @brief 편집기 수명과 무관하게 이름 변경 명령의 결과만 보관한다.
pub(in crate::workspace) struct PendingName
{
    previous: Uuid,
    applied: Uuid,
    object: Uuid,
    row: Comparison,
}

impl PendingName
{
    /// @brief 코어가 변경을 수락한 직후의 개정과 확인 행을 기록한다.
    pub(super) fn new(previous: Uuid, applied: Uuid, object: Uuid, row: Comparison) -> Self
    {
        Self { previous, applied, object, row }
    }

    /// @brief 적용한 이름의 출처가 현재 개정과 일치할 때만 대상 ID를 제공한다.
    pub(in crate::workspace) fn current_object(&self, saved: Uuid, head: Uuid) -> Option<Uuid>
    {
        (saved != head && self.previous == saved && self.applied == head).then_some(self.object)
    }

    /// @brief 저장했거나 다른 편집으로 이동한 개정에는 과거 이름 변경을 표시하지 않는다.
    pub(in crate::workspace) fn review(&self, saved: Uuid, head: Uuid) -> Option<(String, Vec<Comparison>, Option<String>)>
    {
        self.current_object(saved, head)?;
        Some((self.row.0.clone(), vec![self.row.clone()], None))
    }
}
