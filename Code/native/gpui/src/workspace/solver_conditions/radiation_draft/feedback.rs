//! @brief 방사 기록의 주파수 번호와 단위를 수정할 입력에 연결한다.

use super::{FIELDS, RadiationDraft, Workspace};
use super::super::{input_notice, output_controls};
use crate::workspace::input_review::input_detail;
use gpui::{Context, Div, FocusHandle, Stateful, Window};
use tracewave_core::Error;

/// @brief 오류를 발생시킨 수치의 번호를 원래 설정 경로로 찾는다.
fn index(path: &str) -> Option<usize>
{
    FIELDS.iter().position(|(_, _, field)| *field == path)
}

/// @brief 입력창과 이탈 확인에서 같은 항목 이름과 수정 방법을 표시한다.
pub(in crate::workspace::solver_conditions) fn guidance(error: &str) -> String
{
    if let Some((message, path)) = error.rsplit_once(" · ") && let Some(field) = index(path)
    {
        return format!("{} · {}", FIELDS[field].1, input_detail(message));
    }
    error.to_owned()
}

/// @brief 진단이 현재 입력에 속하는지 확인한다.
fn field(error: &str) -> Option<usize>
{
    index(error.rsplit_once(" · ")?.1)
}

/// @brief 원문 진단은 접근성 정보와 도움말로 확인할 수 있게 한다.
fn notice(error: &str) -> Stateful<Div>
{
    input_notice::notice("solver-radiation-edit-error", "방사 기록 입력 확인", error, guidance(error))
}

/// @brief 수치에 속하지 않는 진단은 동작 단추 위에 한 번만 표시한다.
pub(super) fn other(error: Option<&str>) -> Option<Stateful<Div>>
{
    error.filter(|value| field(value).is_none()).map(notice)
}

impl RadiationDraft
{
    /// @brief 원래 입력의 포커스와 안내를 묶어 화면 안에 표시한다.
    pub(super) fn input(&self, index: usize, error: Option<&str>) -> Div
    {
        let alert = error.filter(|value| field(value) == Some(index)).map(notice);
        output_controls::input("solver-radiation-input-group", index, &self.inputs[index], &self.input_focus[index], alert)
    }

    /// @brief 오류가 난 칸으로 바로 이동하고 확인창을 닫은 뒤의 복귀 위치로도 쓴다.
    pub(super) fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>)
        -> (String, Option<FocusHandle>)
    {
        let Error::FieldContext { path, .. } = error else
        {
            return (error.to_string(), None);
        };
        let focus = index(path).map(|index|
        {
            let handle = self.inputs[index].read(cx).focus.clone();
            handle.focus(window, cx);
            handle
        });
        (format!("{error} · {path}"), focus)
    }
}

/// @brief 세 주파수의 제목과 오류 위치가 섞이거나 알 수 없는 경로가 사라지지 않아야 한다.
#[test]
fn radiation_diagnostics_identify_the_frequency_input()
{
    for i in 1..=3
    {
        let error = format!("E_SCHEMA 범위를 확인하십시오. · {}", FIELDS[i].2);
        assert_eq!(field(&error), Some(i));
        assert_eq!(guidance(&error), format!("{} · 범위를 확인하십시오.", FIELDS[i].1));
    }
    assert_eq!(guidance("진단 · 알 수 없는 항목"), "진단 · 알 수 없는 항목");
}
