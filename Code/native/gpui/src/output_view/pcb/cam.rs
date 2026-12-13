//! @brief 같은 검토의 드릴 원문과 전층 제조 Job을 읽는다.

use super::*;

impl OutputView
{
    /// @brief 추정한 파일명이나 레이어 수를 넣지 않고 코어의 Job 원문을 표시한다.
    pub(super) fn job_rows(&self, cx: &mut Context<Workspace>) -> Div
    {
        job::panel(self, cx)
    }
}

/// @brief 같은 Job 자료의 파일 역할과 극성을 Gerber 및 묶음에서 보여 준다.
pub(super) fn cam_file_attributes(file: &Value) -> (&str,&str)
{
    let role = file["FileFunction"].as_str().unwrap_or("역할 미정");
    let polarity = match file["FilePolarity"].as_str()
    {
        Some("Positive") => "양 극성",
        Some("Negative") => "음 극성",
        _ => "극성 미정",
    };
    (role,polarity)
}

/// @brief 미기록 수치는 미정으로 두고 영과 구분한다.
pub(super) fn mm(value: &Value) -> String
{
    let Some(amount) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let text = format!("{amount:.6}");
    format!("{} mm",text.trim_end_matches('0').trim_end_matches('.'))
}
