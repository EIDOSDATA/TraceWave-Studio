//! @brief 사용자 가정·이전 추정치와 적용하지 않은 조건을 보존한다.

use super::*;

/// @brief 문헌 적용 조건, 사용자가 남긴 가정과 생성 당시 미정 항목을 구분한다.
pub(super) fn render(record: &Value) -> Div
{
    let evidence = &record["evidence"];
    let estimate = &record["estimate"];
    let shape_count = record["generated_geometry_count"].as_u64().unwrap_or(0);
    let port_count = record["generated_port_count"].as_u64().unwrap_or(0);
    div().flex().flex_col().gap_2().child(section_title("생성 당시 조건"))
        .child(label("geometry-source-generated",format!("생성 도체 {shape_count}개 · 생성 포트 {port_count}개")))
        .when(!estimate.is_null(), |panel| {
            let verified = match estimate["conditions_verified"].as_bool()
            {
                Some(true) => "확인 기록 있음",
                Some(false) => "미검증",
                None => "미정",
            };
            panel.child(label("geometry-source-estimate-recipe",text(&estimate["recipe"]["label"]).to_owned()))
                .child(label("geometry-source-estimate-size",format!("주파수 {} · 초기 길이 {}",
                    text(&estimate["frequency"]),text(&estimate["length"]))))
                .child(label("geometry-source-estimate-condition",format!("채택 당시 조건 확인 · {verified}")))
                .children(rows(&estimate["recipe"]["conditions"]).iter().enumerate().map(|(index,item)| {
                    label(format!("geometry-source-estimate-clause-{index}"),text(item).to_owned())
                }))
                .child(label("geometry-source-user-assumption",format!("사용자 가정 · {}",text(&estimate["user_assumption"]))))
        })
        .children([
            ("adoption", "채택 가정", &record["assumptions"]),
            ("omitted", "생성에서 생략", &evidence["omitted"]),
            ("unknown", "생성 당시 미정", &evidence["unknown"]),
            ("scope", "검증 범위", &record["limitations"]),
        ].into_iter().filter(|(_,_,items)| !rows(items).is_empty()).map(|(key,heading,items)| {
            div().flex().flex_col().gap_1().child(section_title(heading))
                .children(rows(items).iter().enumerate().map(move |(index,item)| {
                    label(format!("geometry-source-{key}-{index}"),text(item).to_owned())
                }))
        }))
}
