//! @brief 편집기와 저장 검증이 같은 지표별 한계 범위를 사용하도록 한다.

use super::{Error, Project, Result, fields::{METRICS, Metric}, values};

/// @brief 저장 대상과 입력 중인 성능 한계를 같은 단위와 포함 경계로 검사한다.
pub(super) fn check_range(metric: &Metric, value: f64, key: &str) -> Result<()>
{
    if value > metric.maximum || metric.minimum.is_some_and(|minimum| value < minimum)
    {
        return Err(Error::at_path("E_SCHEMA", "목표 한계가 지표의 허용 범위를 벗어났습니다.", key));
    }
    Ok(())
}

impl Project
{
    /// @brief 데스크톱 입력 안내에 필요한 최솟값과 최댓값을 검증에 쓰는 단위로 제공한다.
    /// @return 지원하지 않는 지표는 None이고 하한이 없는 지표는 최솟값만 None이다.
    pub fn desktop_criterion_limits(metric: &str) -> Option<(Option<f64>, f64)>
    {
        METRICS.iter().find(|item| item.name == metric).map(|item| (item.minimum, item.maximum))
    }

    /// @brief 저장 요청을 만들지 않고 직접 입력한 한 칸의 수치와 범위를 저장 시와 같은 진단으로 검사한다.
    pub fn check_desktop_criterion_value(name: &str, entered: &str) -> Result<()>
    {
        let metric = METRICS.iter().find(|item| item.name == name)
            .ok_or(Error::Unsupported("지원하지 않는 목표 지표입니다.").at_field("criteria"))?;
        let key = format!("criteria.{}.value", metric.name);
        let number = values::number_text(entered, &key)?;
        check_range(metric, number, &key)
    }
}

#[cfg(test)]
mod tests
{
    use super::{Error, Project};

    /// @brief 한계에 포함되는 실제 영과 지수 표기 및 하한이 없는 S11을 허용한다.
    #[test]
    fn accepts_inclusive_bounds_and_zero_mantissas()
    {
        for (name, text) in [
            ("s11_db", " -1.25e3 "), ("s11_db", "0"), ("radiation_efficiency", "-0e-500"),
            ("total_efficiency", "1.0"), ("fractional_bandwidth", "2"),
        ]
        {
            assert!(Project::check_desktop_criterion_value(name, text).is_ok());
        }
        assert!(matches!(Project::check_desktop_criterion_value("unknown", "0"), Err(Error::FieldContext { path: "criteria", .. })));
    }

    /// @brief 형식·언더플로와 범위 초과에 대해 원래 오류 번호와 필드 경로를 돌려준다.
    #[test]
    fn invalid_limits_keep_numeric_and_domain_diagnostics()
    {
        for (name, text, expected) in [
            ("s11_db", "0.125", "E_SCHEMA"), ("fractional_bandwidth", "2.01", "E_SCHEMA"),
            ("total_efficiency", "-0.001", "E_SCHEMA"), ("radiation_efficiency", "1.01", "E_SCHEMA"),
            ("s11_db", "   ", "E_UNIT"), ("s11_db", "-1e-500", "E_UNIT"),
            ("total_efficiency", "NaN", "E_UNIT"), ("fractional_bandwidth", "inf", "E_UNIT"),
        ]
        {
            let Err(Error::Diagnostic { code, details, .. }) = Project::check_desktop_criterion_value(name, text) else
            {
                panic!("{name} {text}");
            };
            assert_eq!(code, expected);
            assert_eq!(details["field_path"], format!("criteria.{name}.value"));
        }
    }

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
