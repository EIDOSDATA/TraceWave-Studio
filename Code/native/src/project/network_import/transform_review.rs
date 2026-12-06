//! @brief 원래 채널과 함께 검토할 복소 변환 후보를 현재 개정에 고정한다.

use super::*;

const PREVIEW_CHANNEL_LIMIT: usize = 11;
const PREVIEW_SAMPLE_LIMIT: usize = 201;

impl Project
{
    /// @brief 공개 검토와 같은 후보에서 화면이 선택할 첫 11개 행렬 채널을 읽는다.
    pub fn preview_network_transform_review(&self, input: &Value) -> Result<(Value, Vec<Value>)>
    {
        if input["operation"] != "transform"
        {
            return Err(Error::Unsupported("복소 변환 검토가 필요합니다."));
        }
        let PreparedNetwork {preview,document,files,..} = self.preview_network_candidate(input)?;
        if preview["can_apply"] != true
        {
            return Ok((preview,Vec::new()));
        }
        let entry = document["extensions"][NETWORK_LIBRARY]["datasets"].as_array().into_iter().flatten()
            .find(|entry| entry["id"] == preview["record_id"]).ok_or(Error::Integrity("복소 후보의 자료 참조가 없습니다."))?;
        let bytes = entry["dataset"]["uri"].as_str().and_then(|path| files.get(path))
            .ok_or(Error::Integrity("검토할 복소 후보의 정규 자료가 없습니다."))?;
        let dataset = serde_json::from_slice(bytes)?;
        let table = NetworkPage::decode(&dataset)?;
        let ports = dataset["port_ids"].as_array().ok_or(Error::Integrity("복소 후보의 포트 축이 없습니다."))?.len();
        let pages = (0..(ports * ports).min(PREVIEW_CHANNEL_LIMIT))
            .map(|index| table.page([index / ports,index % ports],0,PREVIEW_SAMPLE_LIMIT))
            .collect::<Result<Vec<_>>>()?;
        Ok((preview,pages))
    }

    /// @brief 같은 검토를 파생 개정으로 한 번 게시하고 선택할 자료를 반환한다.
    pub fn apply_network_transform_review(&mut self, input: &Value, review: &str, command: Uuid) -> Result<Value>
    {
        if input["operation"] != "transform"
        {
            return Err(Error::Unsupported("복소 변환 검토가 필요합니다."));
        }
        let (id,revision) = self.apply_reviewed_network_record(input,review,command,b"tracewave-network-transform")?;
        Ok(json!({"kind":"network","dataset_id":id,"revision_id":revision,"snapshot_id":null}))
    }
}
