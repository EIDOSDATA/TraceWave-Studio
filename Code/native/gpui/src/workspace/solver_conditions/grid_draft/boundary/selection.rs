//! @brief 한 면을 연속 편집하는 동안에만 같은 접근성 명령을 받는다.

use super::Faces;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection
{
    pub(super) face: usize,
    generation: Uuid,
}

impl Selection
{
    /// @brief 새 초안과 검토 창에서 복귀한 초안은 같은 면이라도 이전 명령을 받지 않는다.
    pub(super) fn new(face: usize) -> Self
    {
        Self { face, generation: Uuid::new_v4() }
    }

    /// @brief 같은 면 안에서 선택·초점이 유지되는 동안에는 보조 기술의 참조도 유지한다.
    pub(super) fn select(&mut self, face: usize)
    {
        if self.face != face
        {
            *self = Self::new(face);
        }
    }

    /// @brief 적용 실패 시 첫 미지정 면으로 돌아가 이전 편집 명령을 만료한다.
    pub(super) fn reject(&mut self, values: Faces)
    {
        *self = Self::new(values.iter().position(Option::is_none).unwrap_or(self.face));
    }

    /// @brief 바깥에 공개한 자동화 ID와 별개로 내부 경로만 갱신한다.
    pub(super) fn id(self) -> String
    {
        format!("solver-boundary-anchor-{}", self.generation)
    }
}
