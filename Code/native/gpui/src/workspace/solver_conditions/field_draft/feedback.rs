//! @brief 필드 기록의 진단을 해당 축과 끝점에 연결한다.

use super::{FIELDS, FieldDraft, Region};
use crate::workspace::input_review::input_detail;
use gpui::{Div, Stateful, div, prelude::*, px};

/// @brief 개별 축과 수치 입력을 먼저 검증한 뒤 남은 코어의 공통 경로는 기록 주파수에 연결한다.
pub(super) fn index(path: &str) -> Option<usize>
{
    FIELDS.iter().position(|(_, _, field)| *field == path)
        .or_else(|| (path == "settings.field_probe").then_some(1))
}

/// @brief 편집기와 이탈 확인 양쪽에 항목명과 단위를 표시한다.
fn guidance(error: &str, region: Region) -> String
{
    if let Some((message, path)) = error.rsplit_once(" · ") && let Some(field) = index(path)
    {
        return format!("{} · {}", region.title(field), input_detail(message));
    }
    error.to_owned()
}

/// @brief 편집 중 변경된 진단을 다른 항목에 붙이지 않는다.
fn field(error: &str) -> Option<usize>
{
    index(error.rsplit_once(" · ")?.1)
}

/// @brief 원래 진단과 간단한 안내를 한 곳에서 생성한다.
fn notice(error: &str, region: Region) -> Stateful<Div>
{
    super::super::input_notice::notice("solver-field-error", "필드 기록 입력 확인", error, guidance(error, region))
}

impl FieldDraft
{
    /// @brief 확인창에도 현재 입력 영역과 같은 이름을 표시한다.
    pub(in crate::workspace::solver_conditions) fn guidance(&self, error: &str) -> String
    {
        guidance(error, self.region)
    }

    /// @brief 숫자와 수정 안내를 함께 측정하여 좁은 창에서도 한 번에 읽을 수 있게 한다.
    pub(super) fn input(&self, index: usize, error: Option<&str>) -> Div
    {
        let content = div().id(("solver-field-input-group", index)).flex().flex_col().gap_1()
            .child(self.inputs[index].clone())
            .when_some(error.filter(|value| field(value) == Some(index)), |row, value| row.child(notice(value, self.region)));
        self.input_focus[index].track_input(content).flex_1().min_w(px(210.))
    }
}

/// @brief 조합 중 안내와 공통 진단도 한 번씩 표시한다.
pub(super) fn other(error: Option<&str>, region: Region) -> Option<Stateful<Div>>
{
    error.filter(|value| field(value).is_none()).map(|value| notice(value, region))
}

/// @brief 대역 오류, 끝점 오류, 알 수 없는 진단을 구별한다.
#[test]
fn field_guidance_names_endpoint_and_units()
{
    assert_eq!(guidance("E_SCHEMA 대역 안에 입력하십시오. · settings.field_probe", Region::Volume),
        "기록 주파수 (Hz) · 대역 안에 입력하십시오.");
    assert_eq!(guidance("E_UNIT 유한한 수를 입력하십시오. · settings.field_probe.y_mm[1]", Region::Volume),
        "Y 끝 (mm) · 유한한 수를 입력하십시오.");
    assert_eq!(guidance("좌표 범위 · settings.field_probe.x_mm[0]", Region::Plane(0)),
        "X 단면 좌표 (mm) · 좌표 범위");
    assert_eq!(guidance("원문 · 오류", Region::Volume), "원문 · 오류");
}
