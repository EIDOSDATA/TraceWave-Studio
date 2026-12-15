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

/// @brief 외부 변경으로 저장 기준이 달라진 뒤에는 이 창에서 동작하는 키만 확정할 수 있다.
#[derive(Clone, Copy)]
pub(super) enum Reference
{
    ReadOnly,
    Stored(DesktopShortcuts),
    Applied(DesktopShortcuts),
}

impl Reference
{
    /// @brief 선택한 명령의 현재 기준과 기본값을 같은 순서로 보여 준다.
    pub(super) fn summary(self, command: Command) -> Option<String>
    {
        let (label, keys) = match self
        {
            Self::ReadOnly => return None,
            Self::Stored(keys) => ("저장값", keys),
            Self::Applied(keys) => ("적용값", keys),
        };
        Some(format!("{label} {} · 기본값 {}", command.shortcut(keys), command.shortcut(DesktopShortcuts::default())))
    }
}

/// @brief 키 중복이 생겨도 적용 중인 값과 편집한 초안을 구분한다.
pub(super) fn key_status(
    command: Command, reference: Reference, draft: DesktopShortcuts, rejection: Option<&Rejection>,
) -> String
{
    let (saved, pending, unchanged) = match reference
    {
        Reference::ReadOnly => return "읽기 전용".to_owned(),
        Reference::Stored(keys) => (keys, "미적용 · 기존", "저장됨"),
        Reference::Applied(keys) => (keys, "초안 · 현재", "현재 키"),
    };
    if command.number(saved).is_none()
    {
        return "고정 키".to_owned();
    }
    let mut parts = Vec::new();
    if command.number(saved) != command.number(draft)
    {
        parts.push(format!("{pending} {}", command.shortcut(saved)));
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
        unchanged.to_owned()
    }
    else
    {
        parts.join("\n")
    }
}
