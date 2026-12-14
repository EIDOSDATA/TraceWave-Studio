//! @brief 436의 31·101점 원본과 스윕 결과를 고정해 그림과 공개 비교의 동일성을 점검한다.

mod selection;

use crate::project::recorded_fixture::open_copy;
use crate::{ComparisonQuery, ComplexComparison, Project};
use serde_json::{Value, json};
use std::fs;

const FIXTURE: &str = "TRACEWAVE_S40_COMPARE";

/// @brief 최초 조회에서 받은 원본과 핀을 후속 비교의 입력으로 고정한다.
fn pinned(project: &Project, source: Value) -> Value
{
    let detail = project.describe_result(&source).unwrap();
    json!({"source":source,"pin":detail["pin"]})
}

/// @brief 31점의 모든 페이지에서 정확히 겹치는 11점과 나머지 20점의 미기록을 구분한다.
#[test]
#[ignore = "436 S40의 두 포트 비교 승인 사본이 필요합니다."]
fn approved_frequency_pages_keep_gaps_and_plane_mismatches()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(FIXTURE, root.path(), "Rust",
        "99f50c43ef457911fc36d06d911514238baca039c70b060075c1997091dd1746");
    let state = fs::read(project.root.join("state.json")).unwrap();
    let run = |id| pinned(&project, json!({"kind":"solver","artifact_id":id}));
    let left = run("78e8dd5b-94cf-4369-849f-b27d6b3c8008");
    let right = run("12e00b22-78e8-4b0b-ac1d-feca91953c47");
    let a = project.pinned_magnitude_curve(&left["source"], &left["pin"], [0, 0]).unwrap();
    let b = project.pinned_magnitude_curve(&right["source"], &right["pin"], [0, 0]).unwrap();
    assert_eq!((a.len(), b.len()), (31, 101));
    assert_eq!((b[1].0, b[100].0), (2.02e9, 4e9));
    assert!(b[1].1.is_some());
    assert!(matches!(project.pinned_magnitude_curve(&left["source"], &right["pin"], [0, 0]),
        Err(crate::Error::Integrity(_))));
    let mut matched = 0;
    for offset in [0, 8, 16, 24]
    {
        let query = || ComplexComparison { channel: [0, 0], right_port_order: vec![0, 1], offset, limit: 8 };
        let (page, trace) = project.compare_result_plot(&left, &right, query()).unwrap();
        assert_eq!(page, project.compare_results(&left, &right, ComparisonQuery::Complex(query())).unwrap());
        assert_eq!(page["left"], left);
        assert_eq!(page["right"], right);
        assert_eq!(page["total"], 31);
        assert_eq!(page["next_offset"].as_u64(), (offset < 24).then_some((offset + 8) as u64));
        assert_eq!(trace.len(), (31 - offset).min(8));
        for (index, sample) in trace.iter().enumerate()
        {
            let point = &page["points"][index];
            let ordinal = offset + index;
            let common = ordinal % 3 == 0;
            assert_eq!(point["left_index"], ordinal);
            assert_eq!(point["frequency_hz"].as_f64(), Some(sample.frequency_hz));
            assert_eq!(a[ordinal], (sample.frequency_hz, sample.magnitude[0]));
            assert!(sample.magnitude[0].is_some());
            assert_eq!(sample.magnitude[1].is_some(), common);
            assert_eq!(point["difference_ri"].is_array(), common);
            if common
            {
                matched += 1;
                assert_eq!(point["right_index"], ordinal / 3 * 10);
                assert_eq!(b[ordinal / 3 * 10], (sample.frequency_hz, sample.magnitude[1]));
            }
            else
            {
                assert!(point["right_index"].is_null());
                assert_eq!(point["reasons"], json!(["frequency_missing"]));
            }
        }
        if offset == 0
        {
            assert_eq!(trace[0].frequency_hz, 2e9);
            assert_eq!(trace[0].magnitude.map(|db| format!("{:.8}", db.unwrap())),
                ["-17.56450236", "-17.56450236"]);
            assert_eq!(format!("{:.8}", trace[1].magnitude[0].unwrap()), "-17.68129990");
        }
        if offset == 24
        {
            assert_eq!(trace[0].frequency_hz, 3.6e9);
            assert_eq!(trace[6].frequency_hz, 4e9);
        }
    }
    assert_eq!(matched, 11);
    for offset in [0, 8]
    {
        let query = ComparisonQuery::Conditions { offset, limit: 8 };
        let page = project.compare_results(&left, &right, query).unwrap();
        assert_eq!(page["total"], 16);
        assert_eq!(page["items"].as_array().unwrap().len(), 8);
        assert_eq!(page["next_offset"].as_u64(), (offset == 0).then_some(8));
    }
    let same = run("4077ec09-a792-4de4-ba73-1ea80663e606");
    let s21 = |right_port_order| ComplexComparison { channel: [1, 0], right_port_order, offset: 0, limit: 8 };
    let (valid, trace) = project.compare_result_plot(&left, &same, s21(vec![0, 1])).unwrap();
    assert_eq!(trace.len(), 8);
    assert_eq!(valid["points"][0]["difference_ri"], json!([0., 0.]));
    let (blocked, trace) = project.compare_result_plot(&left, &same, s21(vec![1, 0])).unwrap();
    assert!(trace.is_empty());
    let points = blocked["points"].as_array().unwrap();
    assert_eq!(points.len(), 8);
    for point in points
    {
        assert_eq!(point["left_index"], point["right_index"]);
        assert!(point["difference_ri"].is_null());
        assert!(point["reasons"].as_array().unwrap().contains(&json!("reference_planes_unknown_or_mismatch")));
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}
