//! @brief 새 적층의 유일한 접면만 급전 수정 기준으로 제시하는지 검사한다.

use super::*;

/// @brief 시작 도체를 위에 두어 끝점과 높이 순서가 바뀌어도 포트 참조에 따라 판정하게 한다.
#[test]
fn correction_heights_follow_geometry_and_do_not_extend_public_issues()
{
    let [bottom, middle, top, reference, signal, port] = [1, 2, 3, 4, 5, 6].map(Uuid::from_u128);
    let length = |mm: f64| json!({"dimension":"length","value_si":mm * 0.001});
    let mut candidate = json!({
        "parameters":{"foil":{"quantity":length(0.035)}},
        "stackup":[
            {"id":bottom,"role":"conductor","z_min":length(0.),"thickness":{"parameter_id":"foil"}},
            {"id":middle,"role":"dielectric","z_min":length(0.035),"thickness":length(0.5658)},
            {"id":top,"role":"conductor","z_min":length(0.6008),"thickness":length(0.035)}
        ],
        "geometry":[{"id":reference,"layer_id":top},{"id":signal,"layer_id":bottom}],
        "ports":[{"id":port,"reference_geometry_id":reference,"positive_geometry_id":signal,
            "excitation_box":{"start":[length(5.),length(4.5),length(0.7)],
                "stop":[length(5.),length(4.5),length(0.1)]}}]
    });
    let check = |document: &Value|
    {
        let mut issues = Vec::new();
        let mut surfaces = BTreeMap::new();
        let (_, valid) = review(document, document, &BTreeSet::from([port]), &mut issues, &mut surfaces).unwrap();
        assert!(valid);
        for issue in &issues
        {
            assert_eq!(issue["object_id"], json!(port));
            assert!(issue.get("surface_mm").is_none());
        }
        (issues, surfaces)
    };
    let (issues, surfaces) = check(&candidate);
    assert_eq!(issues.len(), 2);
    assert!((surfaces[&port][0].unwrap() - 0.6008).abs() < 1e-10);
    assert!((surfaces[&port][1].unwrap() - 0.035).abs() < 1e-10);
    candidate["ports"][0]["excitation_box"]["start"][2] = length(0.6008);
    let (issues, surfaces) = check(&candidate);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["endpoint"], "stop");
    assert_eq!(surfaces[&port][0], None);
    candidate["parameters"]["foil"]["quantity"]["value_si"] = Value::Null;
    let (issues, surfaces) = check(&candidate);
    assert_eq!(issues[0]["code"], "port_surface_unresolved");
    assert!(surfaces.is_empty());
}
