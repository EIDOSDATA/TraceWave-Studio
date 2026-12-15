//! @brief 검증한 도체 변경 구간에만 탐색·선택·복사 상태를 연결한다.

use super::{Change, ClipboardItem, Selection, Uuid, Value, rows};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) enum Request
{
    Open,
    Older,
    Newer,
    Retry,
}

/// @brief 복사 성공과 오류 화면 전환을 구분해 만료된 호출에는 초점을 옮기지 않는다.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CopyOutcome
{
    Ignored,
    Copied,
    Rejected,
}

pub(super) struct Records
{
    pub(super) page: Value,
    pub(super) selection: Selection,
    pub(super) failure: Option<String>,
    offset: usize,
    previous: Vec<usize>,
    choices: BTreeMap<usize, String>,
}

impl Records
{
    /// @brief 아직 조회하지 않은 상태와 조회가 거절된 상태를 구분한다.
    pub(super) fn new() -> Self
    {
        Self
        {
            page: Value::Null,
            selection: Selection::new(0),
            failure: None,
            offset: 0,
            previous: Vec::new(),
            choices: BTreeMap::new(),
        }
    }

    /// @brief 원문 확인에 실패하면 상세와 복사 권한, 구간별 선택을 함께 폐기한다.
    fn reject(&mut self, message: String)
    {
        *self = Self { failure: Some(message), ..Self::new() };
    }

    /// @brief 오류가 있는 동안에는 명시적 재조회만 첫 구간을 다시 열 수 있다.
    pub(super) fn destination(&self, request: Request) -> Option<usize>
    {
        match request
        {
            Request::Retry => self.failure.is_some().then_some(0),
            Request::Open => self.failure.is_none().then_some(self.offset),
            Request::Older => self.page["next_offset"].as_u64().and_then(|value| usize::try_from(value).ok()),
            Request::Newer => self.previous.last().copied(),
        }
    }

    /// @brief 탭 복귀 시 현재 구간을 다시 읽고 같은 개정의 선택만 유지한다.
    pub(super) fn load(&mut self, request: Request, read: impl FnOnce(usize) -> Result<Value, String>) -> bool
    {
        let Some(offset) = self.destination(request) else
        {
            return false;
        };
        let page = match read(offset)
        {
            Ok(page) => page,
            Err(message) =>
            {
                self.reject(message);
                return true;
            }
        };
        match request
        {
            Request::Older => self.previous.push(self.offset),
            Request::Newer =>
            {
                self.previous.pop();
            }
            Request::Open | Request::Retry => {}
        }
        let selected = self.choices.get(&offset).and_then(|id|
        {
            rows(&page["rows"]).iter().position(|row| row["revision_id"].as_str() == Some(id.as_str()))
        }).unwrap_or_default();
        self.page = page;
        self.selection = Selection::new(selected);
        self.offset = offset;
        self.failure = None;
        true
    }

    /// @brief 표시한 구간의 도체와 개정을 확인하고 구간별로 선택을 기억한다.
    pub(super) fn choose(&mut self, change: Change) -> bool
    {
        if Change::read(&self.page, change.index) != Some(change)
        {
            return false;
        }
        self.selection.select(change.index);
        self.choices.insert(self.offset, change.revision.to_string());
        true
    }

    /// @brief 선택 후 파일이 교체될 수 있으므로 복사 직전에 원문 전체를 대조한다.
    pub(super) fn copy(&mut self, token: Uuid, target: Change, read: impl FnOnce(usize) -> Result<Value, String>,
        write: impl FnOnce(ClipboardItem)) -> CopyOutcome
    {
        if self.selection.current(token, target, &self.page).is_none()
        {
            return CopyOutcome::Ignored;
        }
        match read(self.offset)
        {
            Ok(page) if page == self.page =>
            {
                if self.selection.copy(token, target, &page, write)
                {
                    return CopyOutcome::Copied;
                }
                return CopyOutcome::Ignored;
            }
            Ok(_) => self.reject("표시한 변경 이력과 다시 읽은 내용이 다릅니다.".to_owned()),
            Err(message) => self.reject(message),
        }
        CopyOutcome::Rejected
    }
}
