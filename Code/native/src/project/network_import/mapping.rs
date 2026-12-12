//! @brief 파일 포트 순서의 명시 조건과 등록 전 복소 행렬 검토를 같은 후보에 고정한다.

use super::{Error, NETWORK_LIBRARY, NetworkFileFormat, NetworkPage, PreparedNetwork, Project, Result,
    SelectedNetworkFile, Uuid, Value, json};

#[cfg(test)]
mod tests;

impl SelectedNetworkFile
{
    /// @brief 원문 순서로 프로젝트 급전과 기준면을 지정한다. 생략한 축은 원문 값을 유지한다.
    /// @param ports 파일의 각 포트에 연결할 급전이다. 미지정 원소의 식별자는 가져오기 규칙을 따른다.
    /// @param planes 파일의 각 포트에 명시할 기준면이다. 미지정 원소는 미정으로 기록한다.
    pub fn set_port_mapping(&mut self, ports: Option<&[Option<Uuid>]>, planes: Option<&[Option<String>]>)
    {
        let mut declarations = json!({});
        if let Some(ids) = ports
        {
            declarations["port_ids"] = json!(ids);
        }
        if let Some(values) = planes
        {
            declarations["reference_planes"] = json!(values);
        }
        self.port_declarations = declarations;
    }
}

impl PreparedNetwork
{
    /// @brief 가져오기와 변환 검토가 공통으로 생성한 후보에서 게시 전 정규 복소 표를 읽는다.
    pub(super) fn review_table(&self) -> Result<(NetworkPage, usize)>
    {
        let entry = self.document["extensions"][NETWORK_LIBRARY]["datasets"].as_array().into_iter().flatten()
            .find(|entry| entry["id"] == self.preview["record_id"])
            .ok_or(Error::Integrity("복소 후보의 자료 참조가 없습니다."))?;
        let bytes = entry["dataset"]["uri"].as_str().and_then(|path| self.files.get(path))
            .ok_or(Error::Integrity("검토할 복소 후보의 정규 자료가 없습니다."))?;
        let dataset = serde_json::from_slice(bytes)?;
        let table = NetworkPage::decode(&dataset)?;
        let ports = dataset["port_ids"].as_array().ok_or(Error::Integrity("복소 후보의 포트 축이 없습니다."))?.len();
        Ok((table, ports))
    }
}

/// @brief 첫 검토 응답과 파서의 실제 해석 및 같은 후보에서 선택할 복소 채널을 보관한다.
pub struct SelectedNetworkReview
{
    preview: Value,
    interpretation: Value,
    table: Option<NetworkPage>,
}

impl SelectedNetworkReview
{
    /// @brief 검토한 개정과 대응을 한 번만 등록할 때 사용하는 공용 검토 응답이다.
    pub fn preview(&self) -> &Value
    {
        &self.preview
    }

    /// @brief 원문의 포트 순서와 열 대응을 실제로 적용한 파서 기록이다.
    pub fn interpretation(&self) -> &Value
    {
        &self.interpretation
    }

    /// @brief 파일을 다시 해석하지 않고 0부터 시작하는 행과 열로 지정한 복소 채널을 읽는다.
    pub fn page(&self, channel: [usize; 2], offset: usize, limit: usize) -> Result<Value>
    {
        let table = self.table.as_ref()
            .ok_or(Error::Conflict("차단된 열 또는 포트 대응을 수정한 뒤 다시 검토하십시오."))?;
        table.page(channel, offset, limit)
    }
}

impl Project
{
    /// @brief 공개 등록과 동일한 후보를 한 번 검토해 첫 채널 외의 복소 표본도 저장 전에 확인한다.
    pub fn review_selected_network_mapping(&self, file: &SelectedNetworkFile, format: NetworkFileFormat<'_>)
        -> Result<SelectedNetworkReview>
    {
        let prepared = self.preview_network_candidate(&file.input(self.head(), format)?)?;
        let table = if prepared.preview["can_apply"] == true
        {
            Some(prepared.review_table()?.0)
        }
        else
        {
            None
        };
        Ok(SelectedNetworkReview
        {
            preview: prepared.preview,
            interpretation: prepared.file_interpretation,
            table,
        })
    }
}
