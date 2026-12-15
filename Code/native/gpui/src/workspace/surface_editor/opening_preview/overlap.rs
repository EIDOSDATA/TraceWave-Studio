//! @brief 같은 표면층의 직사각 개구끼리만 비교한다. 입력 순서와 mm 좌표를 유지한다.

use super::Opening;

#[cfg(test)]
mod tests;

/// @brief 두 축에서 실제로 폭이 있는 교집합만 표시한다. 십진 끝점 덧셈의 반올림 오차를 제외한다.
fn shared_span(a: f64, b: f64, c: f64, d: f64) -> bool
{
    let start = a.max(c);
    let end = b.min(d);
    if end <= start
    {
        return false;
    }
    if start == a && end == b || start == c && end == d
    {
        return true;
    }
    let origin = if end == b
    {
        a
    }
    else
    {
        c
    };
    let scale = origin.abs().max(end.abs()).max((end - origin).abs());
    end - start > 2. * f64::EPSILON * scale
}

impl Opening
{
    /// @brief 포함과 일치도 중첩이다. 변 또는 꼭짓점만 맞닿으면 제외한다.
    fn intersection(self, other: Self) -> Option<Self>
    {
        if !shared_span(self.left, self.right, other.left, other.right)
            || !shared_span(self.bottom, self.top, other.bottom, other.top)
        {
            return None;
        }
        Some(Self
        {
            left: self.left.max(other.left),
            right: self.right.min(other.right),
            bottom: self.bottom.max(other.bottom),
            top: self.top.min(other.top),
        })
    }
}

/// @brief 그림에 표시할 수 없는 작은 교집합이라도 원래 두 입력 행을 유지한다.
pub(super) struct Pair
{
    first: usize,
    second: usize,
    pub(super) area: Opening,
}

/// @brief 계산과 그림에 같은 해석 결과를 사용하고, 미정인 행은 자리를 비워 둔다.
pub(super) struct Scan
{
    pub(super) rows: Vec<Option<Opening>>,
    pub(super) pairs: Vec<Pair>,
}

impl Scan
{
    /// @brief 한 층에서 최대 여덟 개의 입력 행을 각 쌍마다 한 번만 비교한다.
    pub(super) fn read(lines: &[String]) -> Self
    {
        let rows = lines.iter().map(|line| Opening::read(line)).collect::<Vec<_>>();
        let mut pairs = Vec::new();
        for (first, row) in rows.iter().enumerate()
        {
            let Some(row) = row else
            {
                continue;
            };
            for (second, other) in rows.iter().enumerate().skip(first + 1)
            {
                if let Some(other) = other && let Some(area) = row.intersection(*other)
                {
                    pairs.push(Pair { first, second, area });
                }
            }
        }
        Self { rows, pairs }
    }

    /// @brief 각 행과 겹치는 다른 개구의 원래 번호만 입력 순서대로 표시한다.
    pub(super) fn partners(&self, index: usize) -> Option<String>
    {
        let mut names = Vec::new();
        for pair in &self.pairs
        {
            if index == pair.first
            {
                names.push(format!("{}번", pair.second + 1));
            }
            else if index == pair.second
            {
                names.push(format!("{}번", pair.first + 1));
            }
        }
        if names.is_empty()
        {
            return None;
        }
        Some(names.join(", "))
    }

    /// @brief 여러 쌍의 면적을 합산하지 않는다. 같은 영역이 여러 번 겹칠 수 있다.
    pub(super) fn summary(&self) -> Option<String>
    {
        let first = self.pairs.first()?;
        if self.pairs.len() > 1
        {
            return Some(format!("개구 중첩 {}쌍 · 배치도에서 번호를 확인하세요.", self.pairs.len()));
        }
        let width = dimension(first.area.right - first.area.left);
        let height = dimension(first.area.top - first.area.bottom);
        Some(format!("개구 {}번과 {}번 중첩 · 폭 {width} mm · 길이 {height} mm",
            first.first + 1, first.second + 1))
    }
}

/// @brief 입력 자체를 바꾸지 않고 안내하는 길이만 표시 정밀도에 맞춘다.
fn dimension(mm: f64) -> String
{
    if !(0.000_001..1.0e9).contains(&mm)
    {
        return format!("{mm:.8e}");
    }
    format!("{mm:.9}").trim_end_matches('0').trim_end_matches('.').to_owned()
}
