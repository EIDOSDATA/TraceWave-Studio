//! @brief 누른 손잡이와 도면 범위를 고정하고 놓기 직전의 상태를 대조한다.

use crate::board_scene::{Endpoint, EndpointPreview};
use gpui::{Bounds, Pixels, Point};
use uuid::Uuid;

pub(super) struct Drag
{
    pub(super) id: Uuid,
    pub(super) end: Endpoint,
    pub(super) revision: Uuid,
    pub(super) bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    pub(super) position: Point<Pixels>,
    pub(super) preview: Option<EndpointPreview>,
    pub(super) cycled: bool,
}

impl Drag
{
    /// @brief 포인터를 누른 시점에는 도면과 편집 개정을 기록하고 임시 위치를 비워 둔다.
    pub(super) fn new(
        id: Uuid, end: Endpoint, revision: Uuid, bounds: Bounds<Pixels>, origin: Point<Pixels>,
    ) -> Self
    {
        Self { id, end, revision, bounds, origin, position: origin, preview: None, cycled: false }
    }

    /// @brief 단순 누름과 달리 같은 포인터에서 Space로 후보를 고른 경우에는 최소 이동을 요구하지 않는다.
    pub(super) fn intentional_at(&self, position: Point<Pixels>) -> bool
    {
        let delta = position - self.origin;
        (self.cycled && self.position == position) || f64::from(delta.x).hypot(f64::from(delta.y)) >= 2.0
    }

    /// @brief 단순 클릭, 도면 이동이나 창 크기 변경 후의 놓기와 비활성 창의 늦은 입력을 거절한다.
    pub(super) fn can_finish(
        &self, active: bool, bounds: Option<Bounds<Pixels>>, position: Point<Pixels>, head: Uuid,
    ) -> bool
    {
        active && head == self.revision && bounds == Some(self.bounds) && self.bounds.contains(&position)
            && self.intentional_at(position)
    }
}
