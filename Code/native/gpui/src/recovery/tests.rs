//! @brief 검토와 복제 권한이 미완료 작업이나 손상 후보와 섞이지 않도록 확인한다.

use super::comparison::Choice;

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
