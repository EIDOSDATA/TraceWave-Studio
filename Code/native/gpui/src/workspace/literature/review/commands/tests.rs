//! @brief 이전 화면과 다시 만든 검토에 남아 있는 명령을 확인한다.

use super::{Action, Frame, Request, Uuid};

/// @brief 기준 기판에서는 적용하지 않고 복귀 뒤에도 최초 단추를 재사용하지 않는다.
#[test]
fn only_the_visible_candidate_can_be_applied()
{
    let mut frame = Frame::candidate();
    let command = Uuid::new_v4();
    let first = Request { frame, command };
    assert!(first.accepts(Action::Apply, frame, command, true));
    frame.toggle();
    assert!(!first.accepts(Action::Compare, frame, command, true));
    let before = Request { frame, command };
    assert!(!before.accepts(Action::Apply, frame, command, true));
    assert!(before.accepts(Action::Compare, frame, command, true));
    frame.toggle();
    assert!(!first.accepts(Action::Apply, frame, command, true));
    assert!(!before.accepts(Action::Compare, frame, command, true));
    let current = Request { frame, command };
    assert!(current.accepts(Action::Apply, frame, command, true));
    assert!(!current.accepts(Action::Apply, frame, command, false));
}

/// @brief 검토 재생성과 닫기 확인 전의 명령은 입력과 표시가 같아도 모두 차단한다.
#[test]
fn old_actions_expire_after_refresh_or_departure()
{
    let mut frame = Frame::candidate();
    let command = Uuid::new_v4();
    let previous = Request { frame, command };
    let next_command = Uuid::new_v4();
    let mut returned = frame;
    returned.expire();
    for action in [Action::Compare, Action::Apply, Action::Edit, Action::Refresh, Action::Close]
    {
        assert!(!previous.accepts(action, frame, next_command, true));
        assert!(!previous.accepts(action, returned, command, true));
    }
    frame.toggle();
    frame.expire();
    assert!(frame.before());
    let blocked = Request { frame, command };
    assert!(!blocked.accepts(Action::Compare, frame, command, false));
    assert!(blocked.accepts(Action::Edit, frame, command, false));
}
