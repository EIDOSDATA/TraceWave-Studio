//! @brief 편집기와 저장 검증이 같은 지표별 한계 범위를 사용하도록 한다.

use super::{Project, fields::METRICS};

impl Project
{
    /// @brief 데스크톱 입력 안내에 필요한 최솟값과 최댓값을 검증에 쓰는 단위로 제공한다.
    /// @return 지원하지 않는 지표는 None이고 하한이 없는 지표는 최솟값만 None이다.
    pub fn desktop_criterion_limits(metric: &str) -> Option<(Option<f64>, f64)>
    {
        METRICS.iter().find(|item| item.name == metric).map(|item| (item.minimum, item.maximum))
    }
}

#[cfg(test)]
mod tests
{
    use super::Project;

    /// @brief 하한이 없는 S11, 비율 한계와 정의되지 않은 지표를 구별한다.
    #[test]
    fn desktop_limits_distinguish_unbounded_and_unknown_metrics()
    {
        assert_eq!(Project::desktop_criterion_limits("s11_db"), Some((None, 0.)));
        for name in ["radiation_efficiency", "total_efficiency"]
        {
            assert_eq!(Project::desktop_criterion_limits(name), Some((Some(0.), 1.)));
        }
        assert_eq!(Project::desktop_criterion_limits("fractional_bandwidth"), Some((Some(0.), 2.)));
        assert_eq!(Project::desktop_criterion_limits("unknown"), None);
    }
}
