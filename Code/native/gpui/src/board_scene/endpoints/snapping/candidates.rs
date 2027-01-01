//! @brief 포인터 가까이 겹친 도형을 거리순으로 전환하고 같은 위치에서 확정할 때 다시 대조한다.

use super::{Anchor, Coordinate, PickedPoint, Pixels, Point, Projection, distance};

#[cfg(test)]
mod tests;

/// @brief 거리와 기호 우선순위가 같으면 도체 식별자 순으로 열거한 순서를 따른다.
type Rank = (f64, u8, usize);

/// @brief 화면·기판의 위치와 배율이 모두 같을 때만 지난 선택을 이어간다.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Cycle
{
    pointer: Point<Pixels>,
    model: Coordinate,
    scale: f64,
    rank: Rank,
    number: usize,
    count: usize,
}

/// @brief 마우스 이동과 확정은 현재 선택을 유지하고 키 입력만 다음 후보를 요청한다.
#[derive(Clone, Copy)]
pub(crate) struct SnapPointer
{
    pub(crate) position: Point<Pixels>,
    previous: Option<PickedPoint>,
    advance: bool,
}

impl From<Point<Pixels>> for SnapPointer
{
    /// @brief 직전 후보가 없는 첫 입력은 가장 가까운 도형에서 시작한다.
    fn from(position: Point<Pixels>) -> Self
    {
        Self::at(position, None)
    }
}

impl PickedPoint
{
    /// @brief 후보가 하나이면 전환 안내와 키 동작을 모두 생략한다.
    pub(crate) fn next_candidate(self) -> Option<SnapPointer>
    {
        Some(SnapPointer { position: self.cycle?.pointer, previous: Some(self), advance: true })
    }

    /// @brief 도면의 남은 폭에 따라 후보 순서를 분수로도 표시한다.
    pub(crate) fn compact_hint(self) -> Option<String>
    {
        let cycle = self.cycle?;
        Some(format!("후보 {}/{} · Space 전환", cycle.number, cycle.count))
    }

    /// @brief 시각 표식과 접근성 이름에서 같은 순서와 단축키를 읽는다.
    pub(crate) fn cycle_hint(self) -> Option<String>
    {
        let cycle = self.cycle?;
        Some(format!("후보 {}개 중 {}번째 · 도면에서 Space로 전환", cycle.count, cycle.number))
    }
}

impl SnapPointer
{
    /// @brief 포인터가 한 번이라도 이동하면 새 기준으로 가장 가까운 도형을 찾는다.
    pub(crate) fn at(position: Point<Pixels>, previous: Option<PickedPoint>) -> Self
    {
        let previous = previous.filter(|point| point.cycle.is_some_and(|cycle| cycle.pointer == position));
        Self { position, previous, advance: false }
    }

    /// @brief 모든 교차점을 정렬하거나 보관하지 않고 첫 후보와 요청한 순서의 후보만 남긴다.
    pub(super) fn choose(
        self, projection: &Projection, candidates: impl Iterator<Item = (Coordinate, Anchor)>,
    ) -> Option<PickedPoint>
    {
        let model = projection.model(self.position);
        let previous = self.previous.and_then(|point| Some((point.cycle?, point.anchor?)))
            .filter(|(cycle, _)| cycle.model == model && cycle.scale == projection.scale);
        let mut first = None;
        let mut selected = None;
        let mut valid = false;
        let mut count = 0;
        for (order, (point, anchor)) in candidates.enumerate()
        {
            count += 1;
            let rank = (distance(point, model), anchor.priority(), order);
            let item = (rank, point, anchor);
            if first.as_ref().is_none_or(|(best, _, _)| rank < *best)
            {
                first = Some(item);
            }
            if let Some((cycle, prior)) = previous
            {
                let same = rank == cycle.rank && anchor == prior;
                valid |= same;
                if self.advance && rank > cycle.rank
                {
                    if selected.as_ref().is_none_or(|(best, _, _)| rank < *best)
                    {
                        selected = Some(item);
                    }
                }
                else if !self.advance && same
                {
                    selected = Some(item);
                }
            }
        }
        let mut number = 1;
        let mut chosen = first?;
        if let Some((cycle, _)) = previous
            && valid && count == cycle.count && let Some(candidate) = selected
        {
            number = cycle.number + usize::from(self.advance);
            chosen = candidate;
        }
        let (rank, position, anchor) = chosen;
        let cycle = (count > 1).then_some(Cycle {
            pointer: self.position, model, scale: projection.scale, rank, number, count,
        });
        Some(PickedPoint { position, anchor: Some(anchor), cycle })
    }
}
