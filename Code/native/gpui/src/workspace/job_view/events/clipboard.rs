//! @brief 조회용 이벤트 한 건의 표시 내용과 원본 식별자를 같은 선택에서 복사한다.

use super::{ClipboardItem, Uuid, Value, identity, row_label, text};

/// @brief 같은 검색으로 돌아왔을 때에도 다른 실행이나 이전 선택의 명령을 받아들이지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Request
{
    owner: Uuid,
    job: Uuid,
    run: Uuid,
    sequence: u64,
    revision: Option<Uuid>,
}

impl Request
{
    /// @brief 영속 이벤트에 기록된 식별자만 사용하고 미기록 입력 개정을 현재 개정으로 바꾸지 않는다.
    pub(super) fn read(owner: Uuid, row: &Value) -> Option<Self>
    {
        Some(Self
        {
            owner,
            job: identity(&row["job_id"])?,
            run: identity(&row["run_id"])?,
            sequence: row["seq"].as_u64()?,
            revision: identity(&row["revision"]),
        })
    }

    /// @brief 표 아래에서 명령 대상과 당시 상태를 확인하고 전체 식별자는 속성에서 읽는다.
    pub(super) fn caption(&self, state: &str) -> String
    {
        format!("작업 {:.8} · 이벤트 {} · {state}", self.job.to_string(), self.sequence)
    }

    /// @brief 코어가 조회용으로 제한한 한 행만 전달하고 본문이나 전체 작업 JSON을 붙이지 않는다.
    pub(super) fn copy(self, owner: Uuid, selected: Option<&Value>, write: impl FnOnce(ClipboardItem)) -> bool
    {
        let Some(row) = selected.filter(|row| Self::read(owner, row) == Some(self)) else
        {
            return false;
        };
        let value = format!("{}\n작업 {}\n이벤트 {}\n실행 {}\n실행 입력 개정 {}",
            row_label(row), self.job, self.sequence, self.run, text(&row["revision"]));
        write(ClipboardItem::new_string(value));
        true
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 동일 개정에서도 다른 작업과 실행을 구별하는 과거 실행 이벤트를 만든다.
    fn event() -> Value
    {
        json!({
            "job_id": Uuid::from_u128(1), "run_id": Uuid::from_u128(2), "revision": Uuid::from_u128(3),
            "seq": 3, "state": "running", "scope": "openEMS 해석", "process_id": 14748,
            "utc": "2026-12-06T16:04:14Z", "log": "원문 로그", "events": [{"state":"interrupted"}]
        })
    }

    /// @brief 실제 클립보드를 바꾸지 않고 기록 시각과 상태 및 전체 식별자가 한 번만 전달되는지 확인한다.
    #[test]
    fn copy_writes_the_selected_event_without_the_log_or_final_state()
    {
        let row = event();
        let owner = Uuid::new_v4();
        let request = Request::read(owner, &row).unwrap();
        let mut written = Vec::new();
        assert!(request.copy(owner, Some(&row), |item| written.push(item.text().unwrap())));
        assert_eq!(written, [format!("2026-12-06T16:04:14Z · openEMS 해석 · 실행 중 · 작업자 PID 14748\n작업 {}\n이벤트 3\n실행 {}\n실행 입력 개정 {}",
            request.job, request.run, request.revision.unwrap())]);
        assert_eq!(request.caption("실행 중"), "작업 00000000 · 이벤트 3 · 실행 중");
    }

    /// @brief 필터 왕복, 선택 해제와 다른 식별자에서는 쓰기를 전혀 실행하지 않는다.
    #[test]
    fn previous_request_never_copies_a_replacement_row()
    {
        let row = event();
        let owner = Uuid::new_v4();
        let request = Request::read(owner, &row).unwrap();
        let refuse = |_: ClipboardItem| panic!("이전 선택이 새 이벤트를 복사했습니다.");
        assert!(!request.copy(Uuid::new_v4(), Some(&row), refuse));
        assert!(!request.copy(owner, None, refuse));
        for key in ["job_id", "run_id", "revision", "seq"]
        {
            let mut other = row.clone();
            other[key] = json!(Uuid::from_u128(4));
            assert!(!request.copy(owner, Some(&other), refuse));
        }
        let mut other = row;
        other["seq"] = json!(4);
        assert!(!request.copy(owner, Some(&other), refuse));
    }

    /// @brief 입력 개정이 없는 기록도 해당 사실을 명시하고 임의의 개정을 보충하지 않는다.
    #[test]
    fn missing_revision_stays_unrecorded()
    {
        let mut row = event();
        row["revision"] = Value::Null;
        let owner = Uuid::new_v4();
        let request = Request::read(owner, &row).unwrap();
        assert!(request.copy(owner, Some(&row), |item|
        {
            assert!(item.text().unwrap().ends_with("실행 입력 개정 미기록"));
        }));
    }
}
