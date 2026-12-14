//! @brief 격자 오류를 입력 제목과 함께 표시하고 원래 진단 경로도 보존한다.

use super::{FIELDS, GridDraft, boundary};
use crate::workspace::input_review::input_detail;
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 공개 오류 경로와 격자 편집기의 실제 항목 제목을 연결한다.
fn field(error: &str) -> Option<usize>
{
    let (_, path) = error.rsplit_once(" · ")?;
    FIELDS.iter().position(|(_, _, _, key)| *key == path)
}

/// @brief 확인창과 편집기에서 같은 이름으로 잘못된 값을 찾을 수 있게 한다.
pub(in crate::workspace::solver_conditions) fn guidance(error: &str) -> String
{
    let Some((message, path)) = error.rsplit_once(" · ") else
    {
        return error.to_owned();
    };
    let title = if let Some(index) = field(error)
    {
        FIELDS[index].1
    }
    else
    {
        match path
        {
            boundary::FIELD_PATH => "해석 영역의 경계",
            "settings.mesh_policy.air_cell_mm" => "공기 셀 폭 (mm)",
            "settings.mesh_policy.growth_ratio" => "공기 셀 성장률",
            "settings.symmetry_plane" => "급전 PEC 대칭면",
            local if local.starts_with("settings.local_mesh[") => "국부 격자",
            _ => return error.to_owned(),
        }
    };
    format!("{title} · {}", input_detail(message))
}

/// @brief 기계 판독용 경로는 접근성 설명과 도구 설명에 두고, 본문에는 수정 방법을 표시한다.
fn notice(error: &str) -> Stateful<Div>
{
    let message = guidance(error);
    let label = div().id("solver-grid-error").accessibility_id("solver-grid-error")
        .role(Role::Alert).aria_label(error.to_owned()).w_full().min_w_0().p_2().text_sm()
        .border_l_2().border_color(rgb(0x91251e)).text_color(rgb(0x91251e)).bg(rgb(0xffefed))
        .child(message);
    crate::tool_icons::hint(label, "격자 입력 확인", error, None)
}

impl GridDraft
{
    /// @brief 수치와 진단이 함께 보이도록 입력과 설명 전체를 초점 복귀 시 측정한다.
    pub(super) fn field(&self, index: usize, error: Option<&str>) -> Div
    {
        let content = div().flex().flex_col().gap_1().child(self.inputs[index].clone())
            .when_some(error.filter(|value| field(value) == Some(index)), |row, value| row.child(notice(value)));
        self.input_focus[index].track_input(content)
    }
}

/// @brief 격자 수량에 붙이지 못한 진단도 기존 편집 명령 옆에 한 번만 표시한다.
pub(super) fn other(error: Option<&str>) -> Option<Stateful<Div>>
{
    error.filter(|value| field(value).is_none()).map(notice)
}

/// @brief 알려진 항목만 제목으로 변환하고 다른 경로나 사용자 문구는 그대로 둔다.
#[test]
fn guidance_matches_the_editable_field()
{
    let error = "E_UNIT 유한한 숫자를 입력하십시오. · settings.air_padding_mm";
    assert_eq!(guidance(error), "공기 여유 (mm) · 유한한 숫자를 입력하십시오.");
    assert_eq!(field(error), Some(2));
    assert_eq!(guidance("지정 필요 · settings.boundary_conditions"), "해석 영역의 경계 · 지정 필요");
    assert_eq!(guidance("원문 · 알 수 없는 항목"), "원문 · 알 수 없는 항목");
}
