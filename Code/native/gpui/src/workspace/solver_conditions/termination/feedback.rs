//! @brief 계산 단계와 종료 에너지 비율의 오류를 해당 입력 바로 아래에 표시한다.

use super::{FIELDS, TerminationDraft};
use super::super::{input_notice, output_controls};
use crate::workspace::input_review::input_detail;
use gpui::{Div, Stateful, div, prelude::*, px};

/// @brief 내부 원문 경로를 실제로 고칠 항목과 연결한다.
pub(super) fn field(error: &str) -> Option<usize>
{
    let (_, path) = error.rsplit_once(" · ")?;
    FIELDS.iter().position(|item| item.3 == path)
}

/// @brief 편집과 이탈 확인에 동일한 제목과 허용 범위를 표시한다.
pub(in crate::workspace::solver_conditions) fn guidance(error: &str) -> String
{
    if let Some(index) = field(error) && let Some((message, _)) = error.rsplit_once(" · ")
    {
        return format!("{} · {}", FIELDS[index].1, input_detail(message));
    }
    error.to_owned()
}

/// @brief 진단 원문은 도움말과 접근성 정보에 함께 남긴다.
fn notice(error: &str) -> Stateful<Div>
{
    input_notice::notice("solver-stop-error", "종료 조건 입력 확인", error, guidance(error))
}

impl TerminationDraft
{
    /// @brief 키보드로 돌아오면 값과 안내를 한 번에 볼 수 있도록 배치한다.
    pub(super) fn input(&self, index: usize, error: Option<&str>) -> Div
    {
        let group = "solver-stop-input-group";
        if index > 0 && let Some(message) = error.filter(|value| field(value) == Some(index))
        {
            // 수치 오류 복귀 때는 입력 아래의 안내와 적용·취소까지 읽을 수 있도록 입력부터 보여 준다.
            let content = div().id((group, index)).flex().flex_col().gap_1()
                .child(self.inputs[index].clone()).child(notice(message));
            return self.input_focus[index].track_input_section(content).flex_1().min_w(px(210.));
        }
        let alert = error.filter(|value| field(value) == Some(index)).map(notice);
        output_controls::input(group, index, &self.inputs[index], &self.input_focus[index], alert)
    }
}

/// @brief 오류 항목이 없는 경우에만 공통 영역에 표시한다.
pub(super) fn other(error: Option<&str>) -> Option<Stateful<Div>>
{
    error.filter(|value| field(value).is_none()).map(notice)
}
