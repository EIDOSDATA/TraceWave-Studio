//! @brief 목표의 표본 출처를 화면에 묶어 표시할 때 공개 응답과 사용자 원문을 보존한다.

use super::{desktop_sample_groups, json, provenance};

/// @brief 같은 출처로 돌아간 행을 같은 그룹에 넣고 번호 범위만 화면용으로 조판한다.
#[test]
fn grouped_sources_keep_public_text_and_original_references()
{
    let source = json!({"status":"source_default", "display_unit":"MHz", "source_refs":["A/B 1-2"]});
    let edit = json!({"status":"user_entered", "display_unit":"GHz", "source_refs":["변경 사유"]});
    let sampling = json!({"frequencies":[source, source, edit, source]});
    assert_eq!(provenance(&sampling), [
        "1-2,4: source_default / MHz", "1-2,4: A/B 1-2",
        "3: user_entered / GHz", "3: 변경 사유",
    ]);
    let groups = desktop_sample_groups(&sampling);
    assert_eq!(groups[0]["range"], "1~2,4");
    assert_eq!(groups[1]["range"], "3");
    for (index, original) in [source, edit].iter().enumerate()
    {
        for field in ["unit", "status", "source_refs"]
        {
            let key = match field
            {
                "unit" => "display_unit",
                _ => field,
            };
            assert_eq!(groups[index][field], original[key]);
        }
    }
}
