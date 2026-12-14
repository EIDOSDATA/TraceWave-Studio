//! @brief 실행 전 확인의 표시 범위를 저장 개정과 조건, 준비 명령으로 제한한다.

use super::{Status, Uuid, uuid};

#[derive(Clone, Copy)]
pub(super) struct Origin
{
    pub(super) revision: Uuid,
    pub(super) condition: Uuid,
    pub(super) command: Uuid,
}

impl Origin
{
    /// @brief 조건을 옮겨도 진행 중인 작업은 회수하고, 일치하는 화면에만 결과를 보여 준다.
    pub(super) fn visible(self, selected: Option<(Uuid, Uuid)>, status: Option<&Status>) -> Option<&Status>
    {
        if selected != Some((self.revision, self.condition))
        {
            return None;
        }
        status.filter(|item| match item
        {
            Status::Working { command, .. } => *command == self.command,
            Status::Ready(report) =>
            {
                uuid(&report["command_id"]) == Some(self.command)
                    && uuid(&report["revision_id"]) == Some(self.revision)
                    && uuid(&report["condition_id"]) == Some(self.condition)
            }
            Status::Failed(_) => true,
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 다른 조건과 개정, 저장 대기에서는 예전 성공·진행·실패를 표시하지 않는다.
    #[test]
    fn preparation_is_visible_only_for_its_saved_selection()
    {
        let revision = Uuid::from_u128(1);
        let condition = Uuid::from_u128(2);
        let command = Uuid::from_u128(3);
        let origin = Origin { revision, condition, command };
        let selected = Some((revision, condition));
        let report = json!({"revision_id":revision, "condition_id":condition, "command_id":command});
        for status in [
            Status::Working { command, name: "두 포트".to_owned() },
            Status::Ready(report.clone()),
            Status::Failed("이전 조건의 오류".to_owned()),
        ]
        {
            assert!(origin.visible(selected, Some(&status)).is_some());
            assert!(origin.visible(None, Some(&status)).is_none());
            assert!(origin.visible(Some((Uuid::nil(), condition)), Some(&status)).is_none());
            assert!(origin.visible(Some((revision, Uuid::nil())), Some(&status)).is_none());
        }
        for field in ["revision_id", "condition_id", "command_id"]
        {
            let mut stale = report.clone();
            stale[field] = json!(Uuid::nil());
            assert!(origin.visible(selected, Some(&Status::Ready(stale))).is_none());
        }
        let other = Status::Working { command: Uuid::nil(), name: "다른 준비".to_owned() };
        assert!(origin.visible(selected, Some(&other)).is_none());
    }
}
