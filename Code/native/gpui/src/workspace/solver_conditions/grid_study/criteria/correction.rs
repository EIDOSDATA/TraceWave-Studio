//! @brief 같은 항목이 여러 기준에 있어도 실제 입력한 묶음과 칸을 찾는다.

use super::{Entry, Error, LOSS, PORT, RADIATION};

/// @brief 안내와 초점 이동에 같은 전체 경로를 사용한다.
pub(super) fn locate(path: &str) -> Option<(usize, usize, &'static Entry)>
{
    let profiles: [&'static [Entry]; 3] = [&PORT, &RADIATION, &LOSS];
    for (profile, entries) in profiles.into_iter().enumerate()
    {
        if let Some((field, entry)) = entries.iter().enumerate().find(|(_, entry)| entry.path == path)
        {
            return Some((profile, field, entry));
        }
    }
    None
}

/// @brief 잘못된 값을 직접 고칠 수 있는 경우에만 내부 경로를 기준 이름과 허용 범위로 바꾼다.
pub(in super::super) fn guidance(error: &Error) -> Option<(usize, usize, String)>
{
    let Error::FieldContext { path, cause } = error else
    {
        return None;
    };
    let (profile, field, entry) = locate(path)?;
    let reason = match cause.as_ref()
    {
        Error::Schema(reason) | Error::Unit(reason) => *reason,
        _ => return None,
    };
    let text = if reason.starts_with(entry.title)
    {
        reason.to_owned()
    }
    else
    {
        format!("{} · {reason}", entry.title)
    };
    Some((profile, field, text))
}

#[cfg(test)]
mod tests
{
    use super::{Error, LOSS, PORT, RADIATION, guidance, locate};

    /// @brief 같은 이름을 가진 복소 S11 입력은 기준마다 위치와 허용 범위가 다르다.
    #[test]
    fn hint_uses_the_complete_criterion_path()
    {
        assert!(PORT[1].parse("0.251").is_ok());
        let error = RADIATION[6].parse("0.251").unwrap_err();
        let (profile, field, text) = guidance(&error).unwrap();
        assert_eq!((profile, field), (1, 6));
        assert!(text.contains("방사 비교의 복소 S11") && text.contains("0.25"));
        assert!(!text.contains("radiation_profile"));
        let invalid = PORT[1].parse("값").unwrap_err();
        let (profile, field, _) = guidance(&invalid).unwrap();
        assert_eq!((profile, field), (0, 1));
    }

    /// @brief 모든 최소 수준의 초점과 경고 위치가 일치하며 다른 탭의 오류는 그대로 둔다.
    #[test]
    fn focus_and_message_follow_the_same_profile()
    {
        for (index, entry) in [&PORT[0], &RADIATION[0], &LOSS[0]].into_iter().enumerate()
        {
            let (profile, field, _) = locate(entry.path).unwrap();
            let error = entry.parse("2").unwrap_err();
            let (target, slot, _) = guidance(&error).unwrap();
            assert_eq!((index, 0), (profile, field));
            assert_eq!((profile, field), (target, slot));
        }
        let other = Error::FieldContext { path: "settings.frequency_hz", cause: Box::new(Error::Unit("주파수")) };
        assert!(guidance(&other).is_none());
    }
}
