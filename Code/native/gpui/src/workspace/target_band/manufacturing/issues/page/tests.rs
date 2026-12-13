//! @brief 한계별 문제 쪽과 도체 선택을 검사 범위 전환 전후로 대조한다.

use super::{ProblemPage, Uuid};
use serde_json::json;

/// @brief 중복 위반을 제거하고 마지막 쪽에서 한 행으로 줄어도 범위를 벗어나지 않는다.
#[test]
fn problem_page_reselects_visible_rows_without_reusing_a_stale_location()
{
    let conductor = Uuid::new_v4();
    let pending = json!({"rule":"minimum_width","id":"unknown","status":"not_evaluated"});
    let rows = (0..9).map(|index|
    {
        json!({"rule":"minimum_width","id":format!("row-{index}"),"status":"failed","object_ids":[conductor]})
    }).collect::<Vec<_>>();
    let mut report = json!({"issues":[pending,rows[0]],"checks":rows});
    let first = ProblemPage::read(&report, "minimum_width", 0, Some("row-2")).unwrap();
    assert_eq!((first.start, first.count, first.rows.len()), (0, 10, 8));
    assert!(first.matches("row-2", conductor));
    assert!(!first.matches("row-2", Uuid::new_v4()));
    assert!(!first.matches("row-3", conductor));
    let last = ProblemPage::read(&report, "minimum_width", 8, Some("row-2")).unwrap();
    assert!(last.matches("row-8", conductor));
    assert_eq!(last.rows[1]["id"], "unknown");
    report["checks"] = json!([]);
    let short = ProblemPage::read(&report, "minimum_width", 8, Some("row-8")).unwrap();
    assert_eq!((short.start, short.count), (0, 2));
    assert!(!short.matches("row-8", conductor));
    assert!(ProblemPage::read(&report, "minimum_clearance", 8, None).is_none());
}
