//! @brief 도면의 인쇄 표제와 별도로 화면에서 읽는 제목과 쪽수를 정리한다.

/// @brief 자동으로 생성된 구분자만 바꾸고 사용자 이름과 알 수 없는 형식은 보존한다.
pub(super) fn display(value: &str) -> String
{
    if let Some(name) = value.strip_prefix("TraceWave Studio / ")
    {
        return format!("TraceWave Studio · {name}");
    }
    if let Some((scale, paper)) = value.strip_prefix("축척 ").and_then(|line| line.split_once(" / 단위 mm / "))
        && let Some((sheet, pages)) = paper.rsplit_once(" / ")
        && let Some((page, total)) = pages.split_once('/')
        && let (Ok(number), Ok(count)) = (page.parse::<usize>(), total.parse::<usize>())
        && (1..=count).contains(&number)
    {
        return format!("축척 {scale} · 단위 mm · {sheet} · {number}쪽 · 총 {count}쪽");
    }
    value.to_owned()
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 이름과 경로 속 기호를 유지하고 프로그램이 넣은 구분자만 바꾼다.
    #[test]
    fn project_name_keeps_original_separators()
    {
        assert_eq!(display("TraceWave Studio / RF / 안테나 A/B"), "TraceWave Studio · RF / 안테나 A/B");
        assert_eq!(display("설계 / 원본"), "설계 / 원본");
    }

    /// @brief 축척의 자릿수를 유지하고 불완전한 표제에서 쪽수를 추정하지 않는다.
    #[test]
    fn sheet_caption_preserves_precision_and_unknown_rows()
    {
        assert_eq!(display("축척 1.500:1 / 단위 mm / A3 / 2/3"), "축척 1.500:1 · 단위 mm · A3 · 2쪽 · 총 3쪽");
        for value in ["축척 1:1 / 단위 mm / A4 / 1", "축척 1:1 / 단위 mm / A4 / 2/1"]
        {
            assert_eq!(display(value), value);
        }
    }
}
