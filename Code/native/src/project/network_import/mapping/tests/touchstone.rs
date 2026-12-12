//! @brief Touchstone의 파일 포트 수, 비대칭 전송 순서 및 포트별 임피던스를 확인한다.

use super::*;

/// @brief 두 전송 방향의 값이 다를 때 명시한 순서만 적용하고 기준 저항은 파일 순서를 지킨다.
#[test]
fn two_port_order_selects_the_correct_transfer_direction()
{
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    for (order, s12, s21) in [("21_12", 3.0, 2.0), ("12_21", 2.0, 3.0)]
    {
        let text = format!("[Version] 2.1\n# GHz S RI R 50\n[Number of Ports] 2\n[Two-Port Data Order] {order}\n\
            [Number of Frequencies] 1\n[Reference] 50 75\n[Network Data]\n2.4 1 -1 2 -2 3 -3 4 -4\n[End]\n");
        let file = selected(root.path(), "두 급전.s2p", &text);
        let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Touchstone).unwrap();
        assert_eq!(review.interpretation()["two_port_order"], order);
        assert_eq!(review.preview()["descriptor"]["z0_ohm"], json!([[50.0, 0.0], [75.0, 0.0]]));
        for (channel, expected) in [([0, 1], s12), ([1, 0], s21)]
        {
            let sample = &review.page(channel, 0, 1).unwrap()["samples"][0];
            assert_eq!(sample["real"].as_f64(), Some(expected));
            assert_eq!(sample["imag"].as_f64(), Some(-expected));
        }
        let wrong = selected(root.path(), "포트 수 불일치.s3p", &text);
        rejected(&project.review_selected_network_mapping(&wrong, NetworkFileFormat::Touchstone).unwrap(), "E_SCHEMA");
    }
}

/// @brief 세 포트 원문의 각 행을 표시하고 두 포트 전용 순서와 상한 밖의 파일을 거절한다.
#[test]
fn three_port_rows_are_never_interpreted_as_two_port_order()
{
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    let text = "# GHz S RI R 50\n2.4 1 0 2 0 3 0\n4 0 5 0 6 0\n7 0 8 0 9 0\n";
    let file = selected(root.path(), "세 급전.s3p", text);
    let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Touchstone).unwrap();
    assert_eq!(review.preview()["can_apply"], true, "{}", review.preview());
    assert!(review.interpretation()["two_port_order"].is_null());
    assert_eq!(review.page([0, 2], 0, 1).unwrap()["samples"][0]["real"].as_f64(), Some(3.0));
    assert_eq!(review.page([2, 0], 0, 1).unwrap()["samples"][0]["real"].as_f64(), Some(7.0));
    let invalid = "[Version] 2.1\n# GHz S RI\n[Number of Ports] 3\n[Two-Port Data Order] 21_12\n";
    let file = selected(root.path(), "잘못된 순서.s3p", invalid);
    rejected(&project.review_selected_network_mapping(&file, NetworkFileFormat::Touchstone).unwrap(), "E_SCHEMA");
    let file = selected(root.path(), "상한 초과.s13p", text);
    rejected(&project.review_selected_network_mapping(&file, NetworkFileFormat::Touchstone).unwrap(), "E_RESOURCE");
}
