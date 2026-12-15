//! @brief 다시 검사할 수 있는 오류와 저장 기준 자체가 바뀐 경우를 구분한다.

use tracewave_core::Error;

/// @brief 경로 후보를 다시 확인해도 다른 창에서 변경한 사용자 설정은 새 저장 기준이 되지 않는다.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Notice
{
    Idle,
    Status(String),
    Failed(String),
    ChangedElsewhere,
}

impl Notice
{
    /// @brief 잠금 중인 설정은 재시도할 수 있고 저장 기준이 달라진 경우에는 재시작이 필요하다.
    pub(super) fn saved(result: Result<bool, Error>) -> Result<(), Self>
    {
        match result
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(Self::ChangedElsewhere),
            Err(Error::Conflict(message)) => Err(Self::Failed(message.replacen(". ", ".\n", 1))),
            Err(error) => Err(Self::Failed(error.to_string())),
        }
    }

    /// @brief 초안 취소와 재시도 후에도 읽을 수 있도록 저장 당시의 원인과 조치를 남긴다.
    pub(super) fn rejection_reason(&self) -> String
    {
        match self
        {
            Self::ChangedElsewhere =>
            {
                "다른 창에서 경로를 바꿨습니다. Studio를 다시 시작하세요.".to_owned()
            }
            Self::Failed(message) =>
            {
                let reason = message.split_once(' ').filter(|(code, _)| code.starts_with("E_"))
                    .map_or(message.as_str(), |(_, detail)| detail);
                reason.replace('\n', " ")
            }
            Self::Idle | Self::Status(_) => "저장한 경로를 확인한 뒤 다시 검사하세요.".to_owned(),
        }
    }

    /// @brief 창을 열 때 읽은 저장 기준이 더 이상 유효하지 않으면 저장과 경로 변경을 모두 막는다.
    pub(super) fn allows_edit(&self) -> bool
    {
        !matches!(self, Self::ChangedElsewhere)
    }

    /// @brief 검사 응답과 저장 충돌의 수명을 구분한다.
    pub(super) fn clear_transient(&mut self)
    {
        if self.allows_edit()
        {
            *self = Self::Idle;
        }
    }

    /// @brief 초안을 취소한 뒤에는 이미 버린 후보를 기록하라는 안내를 남기지 않는다.
    pub(super) fn message(&self, dirty: bool) -> Option<(&str, bool)>
    {
        match self
        {
            Self::Idle => None,
            Self::Status(text) => Some((text, false)),
            Self::Failed(text) => Some((text, true)),
            Self::ChangedElsewhere if dirty => Some((
                "다른 창에서 작업자 경로가 바뀌어 저장하지 않았습니다.\n후보를 적어 둔 뒤 Studio를 다시 시작해 저장된 경로를 확인하십시오.", true)),
            Self::ChangedElsewhere => Some((
                "후보를 취소했습니다. 현재 적용 경로는 유지됩니다.\n다른 창에서 저장한 경로를 적용하려면 Studio를 다시 시작하십시오.", true)),
        }
    }
}
