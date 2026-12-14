//! @brief 선택 원문과 명시한 프로젝트 대응을 구분하고 동일한 검토 후보에서만 복소 채널을 읽는다.

mod channel;
mod editor;
mod links;
mod render;

#[cfg(test)]
mod tests;

use super::{Draft, ImportFormat, ImportView, Project, Rc, SelectedNetworkFile, Uuid, Value, array};
use tracewave_core::Result;

pub(super) use editor::{Editor, open};
pub(super) use links::Links;

impl ImportView
{
    /// @brief 이전과 이름·원문·형식이 같은 파일에만 사용자가 지정한 대응을 가져온다.
    pub(super) fn reuse_links(&self, source: &SelectedNetworkFile, format: &ImportFormat) -> Links
    {
        self.draft.as_ref().filter(|draft|
        {
            draft.source.name() == source.name() && draft.source.source() == source.source()
                && std::mem::discriminant(&draft.format) == std::mem::discriminant(format)
        }).map_or_else(Links::default, |draft| draft.links.clone())
    }
}

impl Draft
{
    /// @brief 원문 조건을 먼저 읽고 명시한 대응이 있을 때만 별도 복제본에서 다시 검토한다.
    pub(super) fn checked(
        project: &Project, source: Rc<SelectedNetworkFile>, format: ImportFormat, links: Links,
    ) -> Result<Self>
    {
        let initial = project.review_selected_network_mapping(&source, format.core())?;
        let original = initial.preview()["descriptor"].clone();
        let (file, matrix) = if initial.preview()["can_apply"] == true && links.explicit()
        {
            let mut candidate = source.as_ref().clone();
            links.apply(&original, &mut candidate)?;
            let mapped = project.review_selected_network_mapping(&candidate, format.core())?;
            (Rc::new(candidate), mapped)
        }
        else
        {
            (source.clone(), initial)
        };
        Ok(Self
        {
            source,
            file,
            format,
            review: matrix.preview().clone(),
            interpretation: matrix.interpretation().clone(),
            matrix,
            original,
            links,
            command: Uuid::new_v4(),
            channel: [0, 0],
            samples: Default::default(),
            ports: Default::default(),
            mapping_offset: 0,
            invalidated: false,
        })
    }

    /// @brief 검토 목록 길이는 첫 응답의 페이지 크기가 아닌 전체 유효 표본 수를 쓴다.
    pub(super) fn sample_count(&self) -> usize
    {
        self.review["descriptor"]["sample_count"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or_default()
    }

    /// @brief 포트 순서는 검토한 파일에서 읽고 프로젝트의 급전 순서에 맞춰 바꾸지 않는다.
    pub(super) fn port_count(&self) -> usize
    {
        array(&self.review["descriptor"]["port_ids"]).len()
    }
}
