//! @brief 선택 좌표의 경계, 잘못된 원문과 편파의 미정 및 무한대 상태를 검사한다.

use super::{phi_position, polarization_row, selection::{same_page, sample, shifted, state}};
use serde_json::{Value, json};

/// @brief 144 DPI의 두 배율에서 초점 여백과 선택 줄을 남긴 뒤에도 여섯 칸이 두 줄로 감긴 표본을 표시한다.
#[test]
fn selected_angles_fit_above_a_wrapped_sample()
{
    use super::{compact_table_height, direction_padding, px};
    for (height, summary, row) in [(389., 42., 285.), (495., 34., 230.)]
    {
        let viewport = px(height / 1.5);
        let table = compact_table_height(viewport).unwrap() * 1.5;
        assert!(table - px(3.) >= px(row));
        // 선택 각도의 위아래 여백과 테두리, 표와의 간격을 제외하고 초점 여백을 양끝에 남긴다.
        let gap = if height < 400. { 8. } else { 6. };
        let region = table + px(summary + 3. + gap) + direction_padding(viewport) * 3.;
        assert!(region + px(18.) <= px(height));
        if height < 400.
        {
            assert!(px(height - 9.) - region <= px(15.));
        }
    }
    assert_eq!(compact_table_height(px(699.)), Some(px(400.)));
    for height in [700., 1160. / 1.5, 1183. / 1.5]
    {
        assert_eq!(compact_table_height(px(height)), None);
    }
}

/// @brief 두 방사 격자의 시작·경계·마지막 표본을 직접 포함하는 쪽을 선택한다.
#[test]
fn opens_the_page_containing_the_selected_azimuth()
{
    for (phi, first) in [(0, 0), (4, 0), (5, 5), (11, 10), (71, 70)]
    {
        assert_eq!(phi_position(phi).0, first);
    }
}

/// @brief 다음 묶음과 두 행만 남은 마지막 묶음에서도 화면의 행은 0부터 센다.
#[test]
fn selects_the_local_row_on_both_sides_of_a_page_boundary()
{
    for (index, position) in [(4, (0, 4)), (5, (5, 0)), (9, (5, 4)), (10, (10, 0)), (11, (10, 1))]
    {
        assert_eq!(phi_position(index), position);
    }
}

/// @brief 좌우에서 방위각만 이동하고 끝점과 미기록 격자에서 잘못된 색인을 만들지 않는다.
#[test]
fn arrows_keep_the_other_coordinate()
{
    assert_eq!(shifted([1, 4], [7, 12], "right"), Some([1, 5]));
    assert_eq!(shifted([1, 4], [7, 12], "down"), Some([2, 4]));
    assert_eq!(shifted([1, 4], [7, 12], "end"), Some([1, 11]));
    assert_eq!(shifted([0, 11], [7, 12], "up"), Some([0, 11]));
    assert_eq!(shifted([1, 11], [7, 12], "home"), Some([1, 0]));
    assert!(shifted([0, 0], [1, 0], "home").is_none());
    assert!(shifted([0, 1], [1, 1], "left").is_none());
    assert!(shifted([0, 0], [1, 1], "tab").is_none());
}

/// @brief 직접 표본 확인에 필요한 한 행만 작성하고 외부 자료의 실제 결과로 사용하지 않는다.
fn page() -> Value
{
    json!(
    {
        "source": {"kind":"solver","artifact_id":"run"},
        "pin":{"identity_hash":"identity","dataset_sha256":"network"},
        "snapshot":{"revision_id":"input"},
        "theta_offset":1, "theta_deg":[30], "phi_deg":[0,30], "frequency_index":1, "frequency_hz":[2.8e9,3.4e9],
        "interpolation":"none", "electric_field_unit":"V*s/m", "status":"computed_unvalidated",
        "e_theta":[[[0,0],[1.2148028686062389e-14,6.44555583739946e-14]]],
        "e_phi":[[[0,0],[0,0]]],
        "polarization":[[{"axial_ratio_state":"undefined_zero_field"},
            {"axial_ratio_state":"infinite_linear","relative_phase_state":"undefined_zero_component"}]]
    })
}

/// @brief 주파수·각도, 자료 식별자, 계산 개정과 복소 배열 누락 각각을 차단한다.
#[test]
fn direct_selection_requires_the_whole_pinned_row()
{
    let original = page();
    let mut detail = original.clone();
    detail["source_revision"] = json!({"id":"input"});
    assert!(same_page(&detail, &original, 1, 1, 1));
    assert!(!same_page(&detail, &original, 0, 1, 1));
    assert!(!same_page(&detail, &original, 1, 0, 1));
    assert!(!same_page(&detail, &original, 1, 1, 2));
    for key in ["source", "snapshot", "pin", "e_theta", "e_phi", "polarization", "interpolation"]
    {
        let mut other = original.clone();
        other[key] = Value::Null;
        assert!(!same_page(&detail, &other, 1, 1, 1));
    }
}

/// @brief 선편파·원편파·타원편파와 영 전계를 구분하고 복사에 표시용 반올림을 적용하지 않는다.
#[test]
fn copying_never_rounds_or_replaces_undefined_phase_with_zero()
{
    let source = page();
    let item = sample(&source, 1, 1);
    assert_eq!(item["frequency_hz"], 3.4e9);
    assert_eq!(item["e_theta_ri"], source["e_theta"][0][1]);
    assert!(item["polarization"]["relative_phase_deg"].is_null());
    assert!(state(&item["polarization"]).contains("상대 위상 미정"));
    assert!(polarization_row(&source, 1).1[5].contains("∞ dB"));
    for (key, title) in [("circular", "원편파"), ("elliptical", "타원편파"), ("undefined_zero_field", "영 전계")]
    {
        assert!(state(&json!({"axial_ratio_state":key})).contains(title));
    }
}
