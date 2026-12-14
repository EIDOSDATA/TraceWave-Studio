//! @brief 등록 전 검토와 영수증에서 같은 첨부 용도와 파일 형식을 사용한다.

/// @brief 첨부 용도를 표시하며 등록된 역할 코드는 그대로 둔다.
pub(crate) fn role_label(role: &str) -> &'static str
{
    match role
    {
        "calibration" => "교정",
        "specimen" => "시료",
        "environment" => "환경",
        "processing" => "외부 처리",
        _ => "기타",
    }
}

/// @brief MIME 형식은 표시 단계에서만 읽기 쉽게 풀고 외부 형식은 두 요소를 모두 남긴다.
pub(crate) fn media_label(media: &str) -> String
{
    match media
    {
        "application/pdf" => "PDF 문서",
        "application/json" => "JSON 자료",
        "text/csv" => "CSV 표",
        "text/plain" => "텍스트 문서",
        "image/png" => "PNG 이미지",
        "image/jpeg" => "JPEG 이미지",
        "application/octet-stream" => "바이너리 파일",
        _ => return media.replace('/', " · "),
    }.to_owned()
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 알려진 문서와 외부 계측 형식의 표시를 구분한다.
    #[test]
    fn attachment_labels_preserve_external_subtypes()
    {
        assert_eq!(role_label("specimen"), "시료");
        assert_eq!(role_label("calibration"), "교정");
        assert_eq!(media_label("text/csv"), "CSV 표");
        assert_eq!(media_label("text/plain"), "텍스트 문서");
        assert_eq!(media_label("application/vnd.example+json"), "application · vnd.example+json");
    }
}
