//! @brief 원문에서 지정되지 않은 대응과 사용자가 명시한 급전 및 기준면을 구분한다.

use super::{SelectedNetworkFile, Uuid, Value, array};
use tracewave_core::{Error, Result};

/// @brief 포트가 없는 프로젝트에서도 파일의 원래 순서와 축을 그대로 유지한다.
#[derive(Clone, Default)]
pub(in crate::result_view::import) struct Links
{
    pub(super) ids: Vec<Option<Uuid>>,
    pub(super) planes: Vec<Option<String>>,
}

impl Links
{
    /// @brief 기존 원문의 기준면은 사용자가 직접 명시한 값과 구분한다.
    /// @brief 프로젝트 대응을 지정하지 않은 자료 포트에는 급전을 추정하지 않는다.
    pub(in crate::result_view::import) fn feed(&self, index: usize) -> Option<Uuid>
    {
        self.ids.get(index).copied().flatten()
    }

    pub(super) fn explicit(&self) -> bool
    {
        self.ids.iter().any(Option::is_some) || self.planes.iter().any(Option::is_some)
    }

    /// @brief 일부 기준면만 입력한 경우 나머지 축에 있던 원문 기준면을 지우지 않는다.
    pub(super) fn effective_planes(&self, original: &Value) -> Result<Option<Vec<Option<String>>>>
    {
        let count = array(&original["port_ids"]).len();
        if count == 0 || self.ids.len() != count || self.planes.len() != count
        {
            return Err(Error::Conflict("포트 수가 달라졌습니다. 기존 급전과 기준면 대응을 확인하십시오."));
        }
        if self.planes.iter().all(Option::is_none)
        {
            return Ok(None);
        }
        let mut planes = self.planes.clone();
        for (index, entry) in planes.iter_mut().enumerate()
        {
            if entry.is_none()
            {
                *entry = original["reference_planes"][index].as_str().map(str::to_owned);
            }
        }
        Ok(Some(planes))
    }

    /// @brief 명시하지 않은 축은 가져오기 기본 동작에 맡기고 원문을 복제한 후보에만 전달한다.
    pub(super) fn apply(&self, original: &Value, file: &mut SelectedNetworkFile) -> Result<()>
    {
        let ids = self.ids.iter().any(Option::is_some).then_some(self.ids.as_slice());
        let planes = self.effective_planes(original)?;
        file.set_port_mapping(ids, planes.as_deref());
        Ok(())
    }
}

/// @brief 한 프로젝트 급전을 서로 다른 파일 포트에 중복 지정했는지 확인한다.
pub(super) fn duplicated(ids: &[Option<Uuid>]) -> Option<(usize, usize)>
{
    for (index, id) in ids.iter().enumerate()
    {
        if id.is_some() && let Some(first) = ids[..index].iter().position(|previous| previous == id)
        {
            return Some((first, index));
        }
    }
    None
}
