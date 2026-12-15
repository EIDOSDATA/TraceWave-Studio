//! @brief 같은 물체에 다시 연 편집이나 조합 중인 입력에 이전 이탈 결정을 쓰지 않는다.

use super::*;

/// @brief 양끝 공백과 입력 삭제를 실제 변경으로 처리하고 단위와 기존 문자열을 보존한다.
#[test]
fn compares_the_exact_uncommitted_text()
{
    assert!(changed("이름", "현재", "현재").is_none());
    let row = changed("기판 이름", "기판 01", " 기판 01 ").unwrap();
    assert_eq!(row, ("기판 이름".to_owned(), "기판 01".to_owned(), " 기판 01 ".to_owned()));
    let empty = changed("폭 (mm)", "2.000", "").unwrap();
    assert_eq!(empty.0, "폭 (mm)");
    assert_eq!(empty.1, "2.000");
    assert!(empty.2.is_empty());
}

/// @brief 이전 검토의 명령·객체·개정과 값이 모두 같은 경우에만 승인할 수 있다.
#[test]
fn never_routes_a_stale_decision_to_the_next_editor()
{
    let owner = Owner
    {
        editor: Editor::ObjectName,
        object: Uuid::from_u128(1),
        command: Uuid::from_u128(2),
        revision: Uuid::from_u128(3),
    };
    let rows = [changed("도체 이름", "도체 01", "다른 도체").unwrap()];
    assert!(matches_review(owner, &rows, owner, &rows, false));
    assert!(!matches_review(owner, &rows, owner, &rows, true));
    for other in [
        Owner { editor: Editor::Drawing, ..owner },
        Owner { editor: Editor::PortConditions, ..owner },
        Owner { editor: Editor::PortExcitation, ..owner },
        Owner { editor: Editor::PortTerminals, ..owner },
        Owner { editor: Editor::PortRegion, ..owner },
        Owner { editor: Editor::SolverGrid, ..owner },
        Owner { editor: Editor::SolverField, ..owner },
        Owner { editor: Editor::SolverRadiation, ..owner },
        Owner { editor: Editor::SolverTermination, ..owner },
        Owner { editor: Editor::SolverLoss, ..owner },
        Owner { editor: Editor::GeometryProperties, ..owner },
        Owner { object: Uuid::from_u128(4), ..owner },
        Owner { command: Uuid::from_u128(5), ..owner },
        Owner { revision: Uuid::from_u128(6), ..owner },
    ]
    {
        assert!(!matches_review(owner, &rows, other, &rows, false));
    }
    let latest = [changed("도체 이름", "도체 01", "한 번 더 편집").unwrap()];
    assert!(!matches_review(owner, &rows, owner, &latest, false));
}
