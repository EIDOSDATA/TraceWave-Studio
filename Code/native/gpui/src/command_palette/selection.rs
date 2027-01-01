//! @brief 명령 찾기의 검색 결과와 실제 선택이 유효한 동안에만 입력 동작을 유지한다.

use super::Command;
use uuid::Uuid;

/// @brief 같은 검색어나 같은 명령으로 돌아와도 이전의 실행·초점 요청을 재사용하지 않는다.
pub(super) struct Selection
{
    generation: Uuid,
    shortcuts: Uuid,
    query: String,
    composing: bool,
    selected: Option<Command>,
    first_click: Option<Command>,
}

impl Selection
{
    /// @brief 명령 창을 새로 열 때마다 별도의 동작 식별자를 발급한다.
    pub(super) fn new() -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            shortcuts: Uuid::nil(),
            query: String::new(),
            composing: false,
            selected: None,
            first_click: None,
        }
    }

    /// @brief 검색이나 선택이 바뀌면 대기 중인 클릭과 이전 접근성 단추를 함께 만료시킨다.
    fn invalidate(&mut self)
    {
        self.generation = Uuid::new_v4();
        self.first_click = None;
    }

    /// @brief 적용한 단축키가 바뀌면 검색어와 조합 상태만 보존한다.
    pub(super) fn update_shortcuts(&mut self, shortcuts: Uuid) -> bool
    {
        if self.shortcuts == shortcuts
        {
            return false;
        }
        self.shortcuts = shortcuts;
        self.selected = None;
        self.invalidate();
        true
    }

    /// @brief 새 단축키로 목록을 다시 그릴 때까지 이전 명령 실행을 보류한다.
    pub(super) fn current_shortcuts(&self, shortcuts: Uuid) -> bool
    {
        self.shortcuts == shortcuts
    }

    /// @brief 검색 입력이 먼저 바뀌고 관찰 통지가 도착하기 전에도 이전 행과 실행 단추를 거절한다.
    pub(super) fn accepts_action(&self, generation: Uuid, shortcuts: Uuid, committed: Option<&str>) -> bool
    {
        self.generation == generation && self.current_shortcuts(shortcuts)
            && !self.composing && committed == Some(self.query.as_str())
    }

    /// @brief 커서만 옮겼을 때는 선택을 보존하고 같은 한글의 조합과 확정은 구분한다.
    pub(super) fn update_query(&mut self, value: &str, composing: bool) -> bool
    {
        if self.query == value && self.composing == composing
        {
            return false;
        }
        self.query = value.to_owned();
        self.composing = composing;
        self.selected = None;
        self.invalidate();
        true
    }

    /// @brief 검색 직후에는 첫 명령을 사용하고 이후에는 사용자가 선택한 명령을 따른다.
    pub(super) fn selected(&self) -> Option<Command>
    {
        self.selected
    }

    /// @brief 키보드와 포인터가 같은 행에 초점을 돌려줄 때는 단추를 다시 만들지 않는다.
    pub(super) fn choose(&mut self, command: Command)
    {
        if self.selected != Some(command)
        {
            self.selected = Some(command);
            self.invalidate();
        }
    }

    /// @brief Windows가 같은 좌표의 클릭을 묶어도 현재 목록의 같은 명령을 두 번 누른 경우에만 실행한다.
    pub(super) fn click(&mut self, command: Command, count: usize) -> bool
    {
        self.choose(command);
        let run = count == 2 && self.first_click == Some(command);
        self.first_click = (count == 1).then_some(command);
        run
    }

    /// @brief 창을 그릴 때의 식별자를 이벤트 처리 시점에 대조한다.
    pub(super) fn generation(&self) -> Uuid
    {
        self.generation
    }
}
