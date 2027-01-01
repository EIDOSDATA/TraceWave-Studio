//! @brief 검증 실패 후 코어가 알려 준 필드의 입력과 초점을 유지한다.

use crate::workspace::input_review::input_detail;
use super::{BandDraft, BandFields, Error, FREQUENCIES, Workspace};
use super::super::criteria::METRICS;
use gpui::{Context, Div, FocusHandle, Role, Stateful, Window, div, prelude::*, rgb};

/// @brief 적용 시 지목한 입력 옆에서 한 번만 표시하고, 그 외 진단은 적용 단추에 둔다.
pub(in crate::workspace::target_band) struct DraftAlert<'a>
{
    pub(super) rejected: Option<&'a FocusHandle>,
    pub(super) banner: Option<Stateful<Div>>,
}

impl DraftAlert<'_>
{
    pub(in crate::workspace::target_band) fn take_for(&mut self, input: &FocusHandle) -> Option<Stateful<Div>>
    {
        if self.rejected == Some(input)
        {
            return self.banner.take();
        }
        None
    }
}

/// @brief 입력 오류는 해결 문구를 먼저 표시하고 원본 진단은 접근성 이름과 도구 설명에 유지한다.
pub(super) fn alert(error: &str) -> Stateful<Div>
{
    let message = input_detail(error);
    let text = format!("적용할 수 없습니다. {message}");
    let banner = div().id("target-band-draft-error").accessibility_id("target-band-draft-error")
        .role(Role::Alert).aria_label(format!("적용할 수 없습니다. {error}"))
        .p_2().border_l_2().border_color(rgb(0x912622)).bg(rgb(0xffeeee))
        .text_color(rgb(0x912622)).child(text);
    crate::tool_icons::hint(banner, "목표 입력 진단", error, None)
}

/// @brief 오류 경로를 편집기에서 사용한 항목명으로 읽고 원래 진단 번호를 유지한다.
fn field_message(error: &str, path: &str, index: Option<usize>) -> String
{
    let title = match path
    {
        "sampling.explicit" => index.map(|row| format!("명시 표본 {}번", row + 1)),
        "sampling.count" => Some("등간격 표본 수".to_owned()),
        "reason" => Some("변경 사유".to_owned()),
        _ =>
        {
            let metric = path.strip_prefix("criteria.").and_then(|suffix| suffix.split_once('.'));
            METRICS.iter().find(|(key, _)| metric.is_some_and(|(name, _)| name == *key))
                .map(|(_, title)| format!("{title} 한계"))
                .or_else(|| frequency_index(path).map(|index| FREQUENCIES[index].1.to_owned()))
        }
    };
    let detail = input_detail(error);
    let prefix = &error[..error.len() - detail.len()];
    let message = match detail
    {
        "명시 표본은 Hz/kHz/MHz/GHz 단위를 사용하십시오." => "숫자 뒤에 Hz, kHz, MHz, GHz 중 하나를 입력하십시오.",
        "목표의 지정 안 함/미정/직접 입력을 선택하십시오." => "지정 안 함, 미정, 직접 입력 중 하나를 선택하십시오.",
        _ => detail,
    };
    if let Some(title) = title.filter(|name| !message.starts_with(name.as_str()))
    {
        return format!("{prefix}{title} · {message}");
    }
    format!("{prefix}{message}")
}

/// @brief 확인창과 편집 화면에서 같은 원본 진단 경로를 사용한다.
fn field_path(error: &Error) -> &str
{
    match error
    {
        Error::FieldContext { path, .. } => *path,
        Error::Diagnostic { details, .. } => details["field_path"].as_str().unwrap_or_default(),
        _ => "",
    }
}

impl BandDraft
{
    /// @brief 별도 하단 안내가 없는 성능 기준 오류도 확인창에서 지표와 거절 이유를 함께 읽는다.
    pub(in crate::workspace::target_band) fn criterion_error(&self, cx: &Context<Workspace>) -> Option<String>
    {
        let BandFields::Criteria(criteria) = &self.fields else
        {
            return None;
        };
        let error = criteria.first_error(cx)?;
        Some(field_message(&error.to_string(), field_path(&error), None))
    }

    /// @brief 표본 목록 진단에 한해서만 원래 개정과 적용 요청으로 오류 행을 찾는다.
    pub(super) fn correct_input(
        &mut self, project: &tracewave_core::Project, error: &Error, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> (Option<FocusHandle>, String)
    {
        let path = field_path(error);
        let message = error.to_string();
        if path == "reason" && self.reason.read(cx).value().trim().is_empty()
        {
            return (self.diagnostic_focus(path, cx), missing_reason(&message));
        }
        if path == "sampling.explicit"
            && let Ok((values, _)) = self.changes(cx)
            && let Some(index) = project.desktop_sample_error_index(self.expected, self.target, self.preset.as_deref(), &values)
            && let Some(samples) = self.samples_mut()
            && let Some(focus) = samples.reveal_error(index, window, cx)
        {
            return (Some(focus), field_message(&message, path, Some(index)));
        }
        (self.diagnostic_focus(path, cx), field_message(&message, path, None))
    }

    /// @brief 진단에 없는 수치나 초안을 새로 만들지 않고 표시 중인 입력만 선택한다.
    fn diagnostic_focus(&mut self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        if let BandFields::Criteria(criteria) = &mut self.fields
        {
            // 사유 등 다른 오류가 오면 이전 지표에 연결된 안내도 해제한다.
            let focus = criteria.diagnostic_focus(path, cx);
            if path != "reason"
            {
                return focus;
            }
        }
        if path == "reason"
        {
            return Some(self.reason.read(cx).focus.clone());
        }
        match &self.fields
        {
            BandFields::Samples(samples) | BandFields::NewTarget { samples, .. } if path.starts_with("sampling.") =>
            {
                samples.diagnostic_focus(path, cx)
            }
            BandFields::Frequencies(inputs) | BandFields::NewTarget { frequencies: inputs, .. } =>
            {
                let index = frequency_index(path)?;
                Some(inputs[index].input.read(cx).focus.clone())
            }
            _ => None,
        }
    }
}

/// @brief 사유가 비었을 때 입력할 내용을 안내하고 코어 진단 번호를 남긴다.
fn missing_reason(error: &str) -> String
{
    let prefix = &error[..error.len() - input_detail(error).len()];
    format!("{prefix}변경 사유를 입력하십시오.")
}

/// @brief 전체 구간 오류는 종료 값, 개별 오류는 해당 수치로 연결한다.
fn frequency_index(path: &str) -> Option<usize>
{
    if path == "band"
    {
        return Some(1);
    }
    FREQUENCIES.iter().position(|(key, _)|
    {
        path == *key || path.strip_prefix(*key).is_some_and(|suffix| suffix.starts_with('.'))
    })
}

#[cfg(test)]
mod tests
{
    use super::frequency_index;

    /// @brief 사유 입력 안내에서 일반 오류와 진단 번호가 있는 오류를 모두 처리한다.
    #[test]
    fn missing_reason_keeps_the_diagnostic_code()
    {
        assert_eq!(super::missing_reason("E_SCHEMA 설계 문자열이 유효하지 않습니다."), "E_SCHEMA 변경 사유를 입력하십시오.");
        assert_eq!(super::missing_reason("입력 확인"), "변경 사유를 입력하십시오.");
    }

    /// @brief 분리할 진단 번호가 없는 경우에는 원문을 보존한다.
    #[test]
    fn only_strips_a_diagnostic_prefix()
    {
        assert_eq!(super::input_detail("E_UNIT 유한한 숫자를 입력하십시오."), "유한한 숫자를 입력하십시오.");
        assert_eq!(super::input_detail("E_단위 확인"), "E_단위 확인");
        assert_eq!(super::input_detail("이름을 입력하십시오."), "이름을 입력하십시오.");
    }

    /// @brief 한계와 표본 진단에 실제 위치를 표시하고 목록 전체 오류에 번호를 만들지 않는다.
    #[test]
    fn labels_the_rejected_input_without_changing_the_error_code()
    {
        let error = "E_UNIT 유한한 숫자를 입력하십시오.";
        assert_eq!(super::field_message(error, "criteria.total_efficiency.value", None),
            "E_UNIT 전체 효율 한계 · 유한한 숫자를 입력하십시오.");
        assert_eq!(super::field_message(error, "sampling.explicit", Some(1)),
            "E_UNIT 명시 표본 2번 · 유한한 숫자를 입력하십시오.");
        assert_eq!(super::field_message(error, "sampling.explicit", None), error);
        let range = "E_SCHEMA 기준 주파수는 목표 대역 안에 있어야 합니다.";
        assert_eq!(super::field_message(range, "band.reference.value", None), range);
    }

    /// @brief BLE 표본의 허용 단위와 GNSS 기준 주파수의 대역 오류는 다른 수정 안내를 쓴다.
    #[test]
    fn wrong_sample_unit_and_out_of_band_reference_keep_their_own_hints()
    {
        let units = "E_UNIT 명시 표본은 Hz/kHz/MHz/GHz 단위를 사용하십시오.";
        assert_eq!(super::field_message(units, "sampling.explicit", Some(1)),
            "E_UNIT 명시 표본 2번 · 숫자 뒤에 Hz, kHz, MHz, GHz 중 하나를 입력하십시오.");
        let range = "E_SCHEMA 기준 주파수는 목표 대역 안에 있어야 합니다.";
        assert_eq!(super::field_message(range, "band.reference.value", None), range);
        assert_eq!(frequency_index("band.reference.unit"), Some(2));
        assert_eq!(frequency_index("sampling.explicit"), None);
    }

    /// @brief 확인창에서 실제 한계 거절 메시지의 코드와 지표 이름, 판정 이유를 모두 유지한다.
    #[test]
    fn criterion_review_preserves_the_rejected_metric_and_reason()
    {
        for (metric, value, expected) in [
            ("s11_db", "0.125", "E_SCHEMA S11 한계 · 목표 한계가 지표의 허용 범위를 벗어났습니다."),
            ("fractional_bandwidth", "2.01", "E_SCHEMA 비대역폭 한계 · 목표 한계가 지표의 허용 범위를 벗어났습니다."),
            ("radiation_efficiency", "NaN", "E_UNIT 방사 효율 한계 · 유한한 숫자를 입력하십시오."),
        ]
        {
            let error = tracewave_core::Project::check_desktop_criterion_value(metric, value).unwrap_err();
            assert_eq!(super::field_message(&error.to_string(), super::field_path(&error), None), expected);
        }
    }

    /// @brief 별도 입력인 표본 개수나 관측 주파수를 대역 주파수로 처리하지 않는다.
    #[test]
    fn target_band_path_points_to_its_own_field()
    {
        assert_eq!(frequency_index("band.start.value"), Some(0));
        assert_eq!(frequency_index("band.end"), Some(1));
        assert_eq!(frequency_index("band.reference.value"), Some(2));
        assert_eq!(frequency_index("observation.frequency"), None);
        assert_eq!(frequency_index("sampling.count"), None);
    }
}
