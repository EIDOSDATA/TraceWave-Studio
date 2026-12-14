//! @brief 명시 주파수 오류를 공용 검증 순서에 따라 데스크톱의 원래 입력 행과 연결한다.

use super::{Project, domain, selected, values};
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 명시 표본 적용 실패 후 편집을 재개할 행의 0부터 시작하는 번호를 찾는다.
    /// @details 기존 개정 또는 프리셋과 변경 필드만 읽는다. 공개 진단과 영수증은 변경하지 않는다.
    /// @return 개정이 바뀌었거나 특정 표본의 오류로 확인할 수 없으면 None을 반환한다.
    pub fn desktop_sample_error_index(
        &self, expected: Uuid, target: Option<Uuid>, preset: Option<&str>, values: &Value,
    ) -> Option<usize>
    {
        if self.head() != expected
        {
            return None;
        }
        let document = self.read_revision(expected).ok()?;
        let original = selected(&document, &json!(target), &json!(preset)).ok()?;
        let mut failed = None;
        if let Ok(candidate) = values::apply_with_sample_index(&document, &original, values, "", &mut failed)
        {
            let _ = domain::band_with_sample_index(&candidate, &mut failed);
        }
        failed
    }
}
