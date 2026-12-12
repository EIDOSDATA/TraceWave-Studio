//! @brief 원문·정규 자료·첫 측정 기록과 새 개정을 한 영수증으로 게시한다.

use super::*;
use crate::project::result_pages::export_files::batch;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 기존 봉인 파일은 내용만 확인하고 이번에 새로 작성하는 파일과 개정만 회수 대상으로 삼는다.
    pub(super) fn publish_measurement_import(&self, files: &BTreeMap<String, Vec<u8>>, id: Uuid,
        revision: &[u8], state: &State) -> Result<()>
    {
        let mut pending = Vec::with_capacity(files.len() + 1);
        for (uri, raw) in files
        {
            if self.verify_existing_measurement_source(uri, raw)?
            {
                continue;
            }
            let (directory, name) = uri.rsplit_once('/').ok_or(Error::Integrity("측정 원문의 게시 폴더가 필요합니다."))?;
            pending.push((self.owned_subfolder(directory)?.join(name), raw.as_slice()));
        }
        self.owned_subfolder(&format!("revisions/{id}"))?;
        pending.push((revision_path(&self.root, id), revision));
        batch::publish(pending, || write_state(&self.root, state))
    }
}
