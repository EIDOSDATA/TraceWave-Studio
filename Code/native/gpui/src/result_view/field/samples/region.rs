//! @brief 봉인된 단면의 원래 표본 번호를 유지한 채 관심 영역을 나눈다.

/// @brief 공개 응답의 256 KiB 한도 안에서 복소수와 위상 배열까지 한 번에 읽을 표본 수다.
const PAGE_SAMPLES: usize = 1024;
const INITIAL_SIDE: usize = 32;

/// @brief 가로와 세로의 시작 위치는 모두 원문 첫 표본을 0으로 센다.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Region
{
    pub u_start: usize,
    pub u_count: usize,
    pub v_start: usize,
    pub v_count: usize,
}

impl Region
{
    /// @brief 처음에는 두 방향 모두 최대 32개를 간격 1로 조회한다.
    pub fn initial(width: usize, height: usize) -> Self
    {
        Self::full(width.min(INITIAL_SIDE), height.min(INITIAL_SIDE))
    }

    /// @brief 사용자가 전체를 선택할 때 생략 없이 실제 단면 크기를 반영한다.
    pub fn full(width: usize, height: usize) -> Self
    {
        Self { u_start: 0, u_count: width, v_start: 0, v_count: height }
    }

    /// @brief 빈 축과 끝점 또는 전체 표본 수의 정수 넘침을 조회 전에 차단한다.
    pub fn fits(self, width: usize, height: usize) -> bool
    {
        self.u_count > 0 && self.v_count > 0
            && self.u_start.checked_add(self.u_count).is_some_and(|end| end <= width)
            && self.v_start.checked_add(self.v_count).is_some_and(|end| end <= height)
            && self.u_count.checked_mul(self.v_count).is_some()
    }

    /// @brief 검증한 영역의 행 순서를 유지한다. 한 행이 응답 한도를 넘을 때만 그 행을 가로로 나눈다.
    pub(super) fn pages(self) -> impl Iterator<Item = Self>
    {
        let columns = self.u_count.clamp(1, PAGE_SAMPLES);
        let rows = PAGE_SAMPLES / columns;
        (0..self.v_count).step_by(rows).flat_map(move |v|
        {
            (0..self.u_count).step_by(columns).map(move |u| Self
            {
                u_start: self.u_start + u,
                u_count: columns.min(self.u_count - u),
                v_start: self.v_start + v,
                v_count: rows.min(self.v_count - v),
            })
        })
    }
}
