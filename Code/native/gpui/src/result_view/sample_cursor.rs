//! @brief 봉인한 회로망 결과의 전체 순번과 화면에 표시한 페이지의 순번을 구별한다.

use serde_json::Value;

pub(super) const PAGE_SIZE: usize = 64;

/// @brief 사용자가 입력한 1부터 시작하는 표본 번호를 검토 범위 안의 0 기준 위치로 변환한다.
/// @param text 조합을 마친 입력이다.
/// @param count 현재 선택한 원본 또는 표시 영역의 전체 표본 수다.
/// @return 범위 안의 위치다. 부호, 소수점, 빈 입력과 범위 초과는 거절한다.
pub(super) fn sample_index(text: &str, count: usize) -> Option<usize>
{
    let digits = text.trim();
    if !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    digits.parse::<usize>().ok()?.checked_sub(1).filter(|index| *index < count)
}

/// @brief 전체 기록의 0 기준 순번을 페이지 시작과 페이지 안의 위치로 나눈다.
pub(super) fn page_position(index: usize) -> (usize, usize)
{
    let marker = index % PAGE_SIZE;
    (index - marker, marker)
}

/// @brief 단추는 전체 기록의 양 끝에서만 순환하며 방향키는 양 끝에서 멈춘다.
#[derive(Clone, Copy)]
pub(super) struct SampleCursor
{
    index: usize,
    total: usize,
}

impl SampleCursor
{
    /// @brief 현재 페이지와 원문 순번이 다르면 다른 표본으로 이동하지 않는다.
    pub(super) fn new(page: &Value, sample: &Value, marker: usize) -> Option<Self>
    {
        let index = usize::try_from(sample["index"].as_u64()?).ok()?;
        let total = usize::try_from(page["total"].as_u64()?).ok()?;
        let (start, position) = page_position(index);
        if index >= total || page["offset"] != start || position != marker
        {
            return None;
        }
        Some(Self { index, total })
    }

    /// @brief 이전과 다음 기록은 한 점만 남은 마지막 페이지도 지나갈 수 있다.
    pub(super) fn adjacent(self, forward: bool) -> usize
    {
        if forward
        {
            return (self.index + 1) % self.total;
        }
        self.index.checked_sub(1).unwrap_or(self.total - 1)
    }

    /// @brief 좌우는 페이지 경계를 넘고 Home과 End는 현재 차트의 처음과 끝을 선택한다.
    pub(super) fn key(self, key: &str) -> Option<usize>
    {
        let (start, _) = page_position(self.index);
        let last = self.total - 1;
        match key
        {
            "left" => Some(self.index.saturating_sub(1)),
            "right" => Some((self.index + 1).min(last)),
            "home" => Some(start),
            "end" => Some((start + PAGE_SIZE - 1).min(last)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{SampleCursor, page_position};
    use serde_json::json;

    /// @brief 한 점부터 마지막 페이지가 한 점인 경우까지 모든 표본의 양방향을 검사한다.
    #[test]
    fn continuous_steps_and_page_limits()
    {
        for total in [1, 31, 64, 65, 101, 128, 129, 1001]
        {
            for index in 0..total
            {
                let (start, marker) = page_position(index);
                let page = json!({"offset":start,"total":total});
                let cursor = SampleCursor::new(&page, &json!({"index":index}), marker).unwrap();
                assert_eq!(cursor.adjacent(true), (index + 1) % total);
                assert_eq!(cursor.adjacent(false), (index + total - 1) % total);
                assert_eq!(cursor.key("left"), Some(index.saturating_sub(1)));
                assert_eq!(cursor.key("right"), Some((index + 1).min(total - 1)));
                assert_eq!(cursor.key("home"), Some(index / 64 * 64));
                assert_eq!(cursor.key("end"), Some((index / 64 * 64 + 63).min(total - 1)));
                assert_eq!(cursor.key("tab"), None);
            }
        }
    }

    /// @brief 빈 페이지, 다른 순번과 전체 수를 벗어난 표본은 무시한다.
    #[test]
    fn refuses_inconsistent_sample()
    {
        let page = json!({"offset":64,"total":101});
        for index in [0, 63, 65, 101, 128]
        {
            assert!(SampleCursor::new(&page, &json!({"index":index}), 0).is_none());
        }
        assert!(SampleCursor::new(&page, &json!({}), 0).is_none());
        assert!(SampleCursor::new(&json!({"offset":0,"total":0}), &json!({"index":0}), 0).is_none());
    }
}
