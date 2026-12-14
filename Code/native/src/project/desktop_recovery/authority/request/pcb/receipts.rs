//! @brief 원문과 선언에서 다시 만든 요청별 해시가 영수증 하나에만 대응하는지 검사한다.

use super::*;

/// @brief 키 원문이 아닌 접수 색인과 응답만 조회 동안 임시로 유지한다.
pub(super) struct Ledger<'a>
{
    project: Uuid,
    pending: BTreeMap<&'a str, (Uuid, &'a Value)>,
    verified: BTreeMap<Uuid, (&'static str, Value)>,
    initial: Option<Uuid>,
}

impl<'a> Ledger<'a>
{
    /// @brief 같은 조각의 중복과 서로 다른 기능의 요청 키 충돌을 먼저 거절한다.
    pub(super) fn new(state: &'a State, id: Uuid) -> Result<Self>
    {
        let mut pending = BTreeMap::new();
        let target = json!(id);
        for (key, entry) in &state.pcb_import_receipts
        {
            if entry.response["upload_id"] != target
            {
                continue;
            }
            if state.receipts.contains_key(key) || state.jobs.contains_key(key) || state.cancellations.contains_key(key)
                || state.archive_receipts.contains_key(key) || state.selection_receipts.contains_key(key)
                || state.measurement_receipts.contains_key(key) || state.study_receipts.contains_key(key)
                || state.rf_validation_receipts.contains_key(key)
                || pending.insert(entry.digest.as_str(), (*key, &entry.response)).is_some()
            {
                return Err(Error::Integrity("PCB 전송과 다른 접수의 키 또는 요청이 중복됩니다."));
            }
        }
        Ok(Self {project:state.project_id, pending, verified:BTreeMap::new(), initial:None})
    }

    /// @brief 원문 대조 전에 등록된 전송 영수증 수를 센다.
    pub(super) fn remaining(&self) -> usize
    {
        self.pending.len()
    }

    /// @brief 접수 당시의 파일별 누계와 마지막 전송 상태를 서로 바꾸지 않는다.
    pub(super) fn check(&mut self, action: &'static str, input: &Value, response: Value) -> Result<()>
    {
        let hash = digest(self.project, &format!("pcb.import.{action}"), input)?;
        let (key, _) = self.pending.remove(hash.as_str()).filter(|(_, original)| *original == &response)
            .ok_or(Error::Integrity("PCB 전송 요청 또는 당시 응답이 원문과 다릅니다."))?;
        if action == "begin"
        {
            self.initial = Some(key);
        }
        self.verified.insert(key, (action, response));
        Ok(())
    }

    /// @brief 선언이나 조각에 대응하지 않은 응답이 남으면 조회를 중단한다.
    pub(super) fn selected(mut self, key: Option<Uuid>, desktop: bool) -> Result<(&'static str, Value)>
    {
        if !self.pending.is_empty()
        {
            return Err(Error::Integrity("보존 원문과 연결할 수 없는 PCB 전송 응답이 있습니다."));
        }
        if desktop && key.is_none()
        {
            return Ok(("desktop", Value::Null));
        }
        key.or(self.initial).and_then(|index| self.verified.remove(&index))
            .ok_or(Error::Integrity("조회한 PCB 원문 전송 응답이 없습니다."))
    }
}
