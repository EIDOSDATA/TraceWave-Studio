//! @brief 명령 이름·사용 문맥·실제 키를 검색하고 수정한 키의 저장값도 찾을 수 있게 한다.

use super::{Command, DesktopShortcuts};

/// @brief 커서 이동을 제외한 검색 내용과 한글 조합 상태의 변화를 구별한다.
#[derive(Default)]
pub(super) struct Query
{
    text: String,
    composing: bool,
}

impl Query
{
    /// @brief 원래 검색어로 돌아와도 그 사이 바뀐 명령은 모두 만료해야 한다.
    pub(super) fn update(&mut self, text: &str, composing: bool) -> bool
    {
        if self.text == text && self.composing == composing
        {
            return false;
        }
        self.text.clear();
        self.text.push_str(text);
        self.composing = composing;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope
{
    All,
    Studio,
    Design,
    Input,
}

impl Scope
{
    pub(super) const ALL: [Self; 4] = [Self::All, Self::Studio, Self::Design, Self::Input];

    /// @brief 필터 제목과 접근성 식별자를 고정한다.
    pub(super) fn info(self) -> (&'static str, &'static str)
    {
        match self
        {
            Self::All => ("preferences-scope-all", "전체 명령"),
            Self::Studio => ("preferences-scope-studio", "본창"),
            Self::Design => ("preferences-scope-design", "설계"),
            Self::Input => ("preferences-scope-input", "입력"),
        }
    }

    /// @brief 동작의 주된 사용 위치를 기준으로 분류한다.
    fn includes(self, command: Command) -> bool
    {
        self == Self::All || self == match command
        {
            Command::Palette | Command::Region => Self::Studio,
            Command::Save | Command::Rename => Self::Design,
            Command::Cancel | Command::Tab => Self::Input,
        }
    }
}

/// @brief 명령 찾기와 마찬가지로 띄어쓰기와 대소문자를 무시한다.
fn compact(text: &str) -> String
{
    text.chars().filter(|ch| !ch.is_whitespace()).collect::<String>().to_lowercase()
}

/// @brief 역방향 키와 이전에 저장한 키는 해당 명령 검색에서만 일치해야 한다.
pub(super) fn matches(command: Command, scope: Scope, query: &str, draft: DesktopShortcuts, saved: DesktopShortcuts) -> bool
{
    if !scope.includes(command)
    {
        return false;
    }
    let (_, title, context) = command.info();
    let (current, previous) = (command.shortcut(draft), command.shortcut(saved));
    let mut terms = vec![compact(title), compact(context), compact(command.context_label()),
        compact(&current), compact(&previous)];
    if command == Command::Region
    {
        terms.push(compact(&format!("Shift+{current}")));
        terms.push(compact(&format!("Shift+{previous}")));
    }
    query.split_whitespace().all(|part|
    {
        let term = compact(part);
        terms.iter().any(|item| item.contains(&term))
    })
}
