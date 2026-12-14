//! @brief 거절한 키 제안과 저장 가능한 초안, 적용한 단축키를 따로 안내한다.

use super::{Command, DesktopShortcuts};

/// @brief 중복 키의 원래 명령과 변경을 시도한 명령을 보관한다.
pub(in crate::preferences) enum Rejection
{
    Occupied { command: Command, owner: Command, key: u8 },
    Invalid(String),
}

impl Rejection
{
    /// @brief 고정 하단에서 충돌한 키, 사용 중인 명령과 다음 조작을 안내한다.
    pub(in crate::preferences) fn notice(&self, draft: DesktopShortcuts) -> (String, String)
    {
        match self
        {
            Self::Occupied { command, owner, key } =>
            {
                let current = command.shortcut(draft);
                let occupied = format!("F{key} · {} 사용 중", owner.info().1);
                let next = format!("{current} 유지 · 다른 키를 선택하세요.");
                let message = format!("{occupied}\n{next}");
                let detail = format!("{occupied} · {next} · 상세 E_CONFLICT");
                (message, detail)
            }
            Self::Invalid(message) => (message.clone(), message.clone()),
        }
    }
}

/// @brief 충돌이 생겨도 이전에 편집한 값과 원래 저장값의 차이는 그대로 남긴다.
pub(super) fn key_status(
    command: Command, saved: Option<DesktopShortcuts>, draft: DesktopShortcuts, rejection: Option<&Rejection>,
) -> String
{
    let Some(saved) = saved else
    {
        return "읽기 전용".to_owned();
    };
    if command.number(saved).is_none()
    {
        return "고정 키".to_owned();
    }
    let mut parts = Vec::new();
    if command.number(saved) != command.number(draft)
    {
        parts.push(format!("미적용 · 기존 {}", command.shortcut(saved)));
    }
    if let Some(Rejection::Occupied { command: selected, owner, .. }) = rejection
    {
        if command == *selected
        {
            parts.push(format!("{} 사용 중", owner.info().1));
        }
        else if command == *owner
        {
            parts.push(format!("{} 유지", command.shortcut(draft)));
        }
    }
    if parts.is_empty()
    {
        "저장됨".to_owned()
    }
    else
    {
        parts.join("\n")
    }
}
