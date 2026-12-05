//! @brief 저장 개정을 되돌리지 않고 실행 취소·다시 실행의 대상을 추적한다.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use uuid::Uuid;

pub(crate) const HISTORY_LIMIT: usize = 128;

/// @brief 현재 개정에 취소나 다시 실행을 한 번 적용하는 요청이다.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct HistoryRequest
{
    pub request_key: Uuid,
    pub command_id: Uuid,
    pub expected_revision: Uuid,
}

/// @brief 이력의 현재 동작 가능 여부와 보존 개수다.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct HistoryStatus
{
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_count: usize,
    pub redo_count: usize,
    pub limit: usize,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Edit
{
    pub before: Uuid,
    pub after: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<Uuid>,
    #[serde(flatten)]
    pub target: EditTarget,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum EditTarget
{
    Conductor { geometry_id: Uuid },
    Archive {
        changed_ids: Vec<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_changed_ids: Option<Vec<Uuid>>,
        #[serde(default)]
        undo_invalidation: Vec<String>,
        #[serde(default)]
        redo_invalidation: Vec<String>,
    },
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction
{
    Undo,
    Redo,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct History
{
    pub undo: VecDeque<Edit>,
    pub redo: VecDeque<Edit>,
}

impl History
{
    pub fn record(&mut self, edit: Edit)
    {
        if self.undo.len() == HISTORY_LIMIT
        {
            self.undo.pop_front();
        }
        self.undo.push_back(edit);
        self.redo.clear();
    }

    pub fn advance(&mut self, direction: Direction) -> Option<Edit>
    {
        let (from, to) = match direction
        {
            Direction::Undo => (&mut self.undo, &mut self.redo),
            Direction::Redo => (&mut self.redo, &mut self.undo),
        };
        let edit = from.pop_back()?;
        to.push_back(edit.clone());
        Some(edit)
    }

    pub fn status(&self) -> HistoryStatus
    {
        HistoryStatus {
            undo_count: self.undo.len(),
            redo_count: self.redo.len(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            limit: HISTORY_LIMIT,
        }
    }
}
