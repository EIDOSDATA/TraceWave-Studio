//! @brief 저장 기준의 외부 변경과 최근 저장 시도의 일시적인 안내를 별도로 관리한다.

use super::Notice;
use tracewave_core::Error;

/// @brief 편집 시작 시의 설정과 배치가 달라졌다는 사실은 저장이 성공해야 해제한다.
pub(in crate::preferences) struct SaveState
{
    changed_elsewhere: bool,
    notice: Option<Notice>,
}

impl SaveState
{
    /// @brief 처음부터 편집할 수 없는 경우의 원인은 읽기 전용 안내에 남긴다.
    pub(in crate::preferences) fn new(notice: Option<Notice>) -> Self
    {
        Self { changed_elsewhere: false, notice }
    }

    /// @brief 원래 키가 현재 디스크에 저장된 값임을 보장할 수 있는지 구분한다.
    pub(in crate::preferences) fn changed_elsewhere(&self) -> bool
    {
        self.changed_elsewhere
    }

    /// @brief 키 입력 오류와 함께 표시할 최근 안내다.
    pub(super) fn notice(&self) -> Option<&Notice>
    {
        self.notice.as_ref()
    }

    /// @brief 평상시 안내와 해결된 일시 오류만 편집 후 지운다.
    pub(super) fn edited(&mut self, dirty: bool)
    {
        if !dirty || !self.notice.as_ref().is_some_and(|notice| notice.alert)
        {
            self.notice = None;
        }
    }

    /// @brief 재시도 중에도 적용값을 저장값으로 단정하지 않는다.
    pub(in crate::preferences) fn begin(&mut self)
    {
        self.notice = Some(Notice::progress("환경설정 저장 중"));
    }

    /// @brief 저장 직전의 원문 대조와 기록에 모두 성공한 경우에만 실행 중인 설정을 교체한다.
    #[must_use]
    pub(in crate::preferences) fn finish(&mut self, result: Result<bool, Error>) -> bool
    {
        match result
        {
            Ok(true) =>
            {
                self.changed_elsewhere = false;
                self.notice = Some(Notice::progress("환경설정을 적용했습니다."));
                true
            }
            Ok(false) =>
            {
                self.changed_elsewhere = true;
                self.notice = None;
                false
            }
            Err(error) =>
            {
                self.notice = Some(Notice::failure(error));
                false
            }
        }
    }
}

/// @brief 같은 기준으로 재시도한 저장이 완료되기 전에는 외부 변경 경고를 유지한다.
#[test]
fn changed_settings_survive_revert_and_busy_retry()
{
    let mut state = SaveState::new(None);
    state.begin();
    assert!(!state.finish(Ok(false)));
    for dirty in [false, true]
    {
        state.edited(dirty);
        assert!(state.changed_elsewhere());
    }
    state.begin();
    assert!(state.changed_elsewhere());
    assert!(!state.finish(Err(Error::Conflict("잠시 후 다시 시도하십시오."))));
    assert!(state.changed_elsewhere());
    assert!(state.notice().unwrap().message.contains("다시 시도"));
    state.begin();
    assert!(state.finish(Ok(true)));
    assert!(!state.changed_elsewhere());
    assert!(!state.notice().unwrap().alert);
}

/// @brief 일시 잠금만 있었다면 초안을 취소할 때 경고가 해제된다.
#[test]
fn busy_retry_is_not_a_mismatched_baseline()
{
    let mut state = SaveState::new(None);
    state.begin();
    assert!(!state.finish(Err(Error::Conflict("잠시 후 다시 시도하십시오."))));
    state.edited(true);
    assert!(state.notice().unwrap().alert);
    state.edited(false);
    assert!(state.notice().is_none());
    assert!(!state.changed_elsewhere());
}
