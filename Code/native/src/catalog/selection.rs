//! @brief 카탈로그의 한 읽기 개정에서 관측과 연결 출처 원문을 함께 봉인한다.

use super::*;
use crate::canonical::catalog_bytes;
use std::collections::BTreeMap;

pub(crate) struct SelectionReader
{
    pub(super) database: Connection,
    metadata: Value,
    rows: BTreeMap<(bool, String), ObservationRow>,
    evidence: Vec<Value>,
}

#[derive(Clone)]
pub(super) struct ObservationRow
{
    pub raw: Value,
    pub digest: String,
    pub publisher: String,
    text: String,
}

impl Catalog
{
    /// @brief 명시한 카탈로그 개정에서 이번 선택에 쓸 한 읽기 연결을 만든다.
    pub(crate) fn selection_reader(&self, catalog_id: &str) -> Result<SelectionReader>
    {
        let (database, metadata) = self.connection()?;
        revision(&metadata, Some(catalog_id), 0)?;
        let mut context = json!({});
        for key in ["catalog_id", "import_version", "source_canonical_sha256", "source_index_sha256"]
        {
            let value = metadata[key].as_str().filter(|value| !value.is_empty())
                .ok_or(Error::Integrity("카탈로그 선택 개정의 출처 식별자가 완전하지 않습니다."))?;
            context[key] = json!(value);
        }
        Ok(SelectionReader {database,metadata:context,rows:BTreeMap::new(),evidence:Vec::new()})
    }
}

impl SelectionReader
{
    pub(crate) fn catalog(&self) -> &Value
    {
        &self.metadata
    }

    pub(crate) fn evidence(&self) -> &[Value]
    {
        &self.evidence
    }

    /// @brief 선택한 관측의 출처까지 확인한 뒤 관측과 근거 ID를 반환한다.
    pub(crate) fn observation(&mut self, id: &str) -> Result<(Value, String)>
    {
        let row = self.complete_row(true, id)?;
        let evidence = self.capture_complete(true, id, &row)?;
        self.observation_source(&row)?;
        Ok((row.raw, evidence))
    }

    pub(super) fn observation_source(&mut self, row: &ObservationRow) -> Result<String>
    {
        let id = row.raw["source_id"].as_str().filter(|source| !source.is_empty())
            .ok_or(Error::Integrity("재료 관측의 출처 ID가 없습니다."))?;
        self.capture_source(id)
    }

    pub(super) fn capture_source(&mut self, id: &str) -> Result<String>
    {
        let source = self.complete_row(false, id)?;
        self.capture_complete(false, id, &source)
    }

    pub(super) fn complete_row(&mut self, observation: bool, id: &str) -> Result<ObservationRow>
    {
        check_text(id, 256, false)?;
        let key = (observation, id.to_owned());
        if let Some(row) = self.rows.get(&key)
        {
            return Ok(row.clone());
        }
        let (id_key, query) = if observation
        {
            ("record_id", "SELECT substr(raw_json,1,4097),substr(raw_sha256,1,65),substr(source_id,1,257),substr(publisher,1,257)
                FROM observations WHERE record_id=?")
        }
        else
        {
            ("source_id", "SELECT substr(raw_json,1,4097),substr(raw_sha256,1,65),NULL,substr(publisher,1,257)
                FROM sources WHERE source_id=?")
        };
        let (raw, digest, source, publisher): (String, String, Option<String>, String) = self.database.query_row(query, [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?,row.get(3)?))
        }).optional()?.ok_or(Error::Resource("선택한 카탈로그 관측 또는 출처가 없습니다."))?;
        if raw.len() > 8192 || raw.chars().count() > 4096
        {
            return Err(Error::Resource("프로젝트에 보존할 카탈로그 원문 한 건의 크기 상한을 초과했습니다."));
        }
        if sha256(raw.as_bytes()) != digest
        {
            return Err(Error::Integrity("선택 원문과 카탈로그의 SHA-256이 일치하지 않습니다."));
        }
        let value: Value = serde_json::from_str(&raw)?;
        if catalog_bytes(&value)? != raw.as_bytes() || value[id_key] != id || (observation && value["source_id"] != json!(source))
        {
            return Err(Error::Integrity("선택한 원문의 ID 또는 관측의 출처 연결이 다릅니다."));
        }
        let row = ObservationRow {raw:value,digest,publisher,text:raw};
        self.rows.insert(key, row.clone());
        Ok(row)
    }

    pub(super) fn capture_complete(&mut self, observation: bool, id: &str, row: &ObservationRow) -> Result<String>
    {
        let entity = if observation {"observations"} else {"sources"};
        let identity = format!("evidence:{}", sha256(&canonical_bytes(&json!([
            "evidence",self.metadata["catalog_id"],entity,id,"complete",[],row.digest,null,
        ]))?));
        self.save_evidence(json!({"id":identity,"entity":entity,"item_id":id,"scope":"complete","pointers":[],
            "original_sha256":row.digest,"snapshot_sha256":row.digest,"raw_json":row.text,"origin":null}))?;
        Ok(identity)
    }

    pub(super) fn save_evidence(&mut self, evidence: Value) -> Result<()>
    {
        if let Some(previous) = self.evidence.iter().find(|entry| entry["id"] == evidence["id"])
        {
            if *previous != evidence
            {
                return Err(Error::Integrity("같은 카탈로그 출처 ID에 다른 사본이 있습니다."));
            }
            return Ok(());
        }
        self.evidence.push(evidence);
        if self.evidence.len() > 256 || canonical_bytes(&json!(self.evidence))?.len() > 128 * 1024
        {
            return Err(Error::Resource("PCB 선택 근거의 전체 크기 상한을 초과했습니다."));
        }
        Ok(())
    }
}
