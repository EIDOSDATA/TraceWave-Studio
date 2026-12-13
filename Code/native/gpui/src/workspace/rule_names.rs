//! @brief 설계 검사 결과와 문제 목록에 공통으로 쓰는 규칙 표시명이다.

/// @brief 규칙의 식별자를 화면에서 쓰는 용어로 바꾼다.
pub(super) fn rule_name(key: &str) -> &str
{
    match key
    {
        "pcb_keepout" => "기판 금지 영역",
        "geometry_coverage" => "도체 치수",
        "board_containment" => "기판 경계",
        "board_width_max" => "기판 X 최대 크기",
        "board_height_max" => "기판 Y 최대 크기",
        "board_diameter_max" => "원형 기판 최대 지름",
        "board_thickness_max" => "적층 전체 최대 두께",
        "parameter_minimum" => "매개변수 하한",
        "parameter_maximum" => "매개변수 상한",
        "parameter_integer" => "매개변수 정수 조건",
        "expected_connected" => "기대 연결",
        "expected_isolated" => "기대 분리",
        "expected_parasitic" => "기생 도체 분리",
        "different_net_short" => "다른 net의 접촉",
        "net_contact" | "contact_uncertain" => "도체 접촉",
        "minimum_width" => "최소 도체 폭",
        "minimum_clearance" => "다른 net의 최소 간격",
        "minimum_edge_clearance" => "최소 기판 외곽 거리",
        "minimum_tool_hole" => "최소 공구 드릴 지름",
        "minimum_annular_ring" => "최소 환형 링",
        "maximum_via_aspect_ratio" => "최대 비아 종횡비",
        "via_tool_relation" => "공구와 완성 홀·도금 관계",
        "manufacturing_coverage" => "치수 미정·미지원 도체",
        "manufacturing_profile" => "제조 규칙 지정",
        _ => key,
    }
}
