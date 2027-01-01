//! @brief 검토와 복제 권한이 미완료 작업이나 손상 후보와 섞이지 않도록 확인한다.

use super::{ReviewSession, comparison::Choice};
use tracewave_core::{DesktopRecoveryPreview, Error, LengthDisplayUnit, Project};

#[test]
fn restored_comparison_is_independent_of_the_archive_review()
{
    let root = std::env::temp_dir().join(format!("tracewave-review-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let path = Project::create_desktop_blank(&root, "복원본", "비교 시험", LengthDisplayUnit::Micrometer).unwrap();
    let preview = DesktopRecoveryPreview::read(&path);
    std::fs::remove_dir_all(&root).unwrap();

    let mut review = ReviewSession::new();
    let archive = review.id;
    let previous = review.scroll.clone();
    previous.set_offset(gpui::point(gpui::px(0.), gpui::px(-541.)));
    review.compare_restored(path.clone(), preview).unwrap();
    assert_ne!(archive, review.id);
    previous.set_offset(gpui::point(gpui::px(0.), gpui::px(-31.)));
    assert_eq!(previous.offset().y, gpui::px(-31.));
    assert_eq!(review.scroll.offset().y, gpui::px(0.));
    assert_eq!(review.report.unwrap().0, path);
    assert!(review.retry_path.is_none());
}

#[test]
fn published_archive_with_unreadable_comparison_keeps_the_restored_path_for_retry()
{
    let mut review = ReviewSession::new();
    let archive = review.id;
    let path = std::path::PathBuf::from("복원본");
    let error = Error::Integrity("개정 원문을 읽을 수 없습니다.");
    assert!(matches!(review.compare_restored(path.clone(), Err(error)), Err(Error::Integrity(_))));
    assert_ne!(archive, review.id);
    assert!(review.report.is_none());
    assert_eq!(review.retry_path, Some(path));
}

#[test]
fn blocked_work_never_offers_to_create_or_open()
{
    for present in [true, false]
    {
        for verified in [true, false]
        {
            assert_eq!(Choice::resolve(false, present, verified), Choice::Inspect);
        }
    }
}

#[test]
fn absent_verified_and_damaged_candidates_have_distinct_choices()
{
    assert_eq!(Choice::resolve(true, false, false), Choice::Original);
    assert_eq!(Choice::resolve(true, true, true), Choice::Both);
    assert_eq!(Choice::resolve(true, true, false), Choice::SavedOnly);
    assert_eq!(Choice::resolve(true, false, true), Choice::Inspect);
}
