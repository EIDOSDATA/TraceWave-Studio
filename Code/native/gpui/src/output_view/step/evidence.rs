//! @brief 저장한 STEP 검수의 판정과 허용차, 몸체별 체적 및 재검수의 출처를 읽는다.

use super::{StepView, Workspace, label, rows};
use gpui::{Context, Div, Stateful, div, prelude::*};
use serde_json::Value;

/// @brief 별도 재수신 보고서의 검수와 게시 시점의 검사를 같은 좌표계에서 읽는다.
pub(super) fn validation(item: &Value) -> &Value
{
    if item["operation_method"] == "export.verify"
    {
        &item["report"]["verification"]
    }
    else
    {
        &item["report"]
    }
}

/// @brief 같은 커널의 재수신만으로 외부 교환에 대한 판정을 새로 만들지 않는다.
pub(super) fn independent(item: &Value) -> &'static str
{
    if item["state"] != "completed"
    {
        return "STEP 생성과 독립 교환 검수는 별도입니다. 외부 수신은 확인되지 않았습니다.";
    }
    let check = validation(item);
    if check["kernel_independent"] == false || item["result"]["kernel_independent"] == false
    {
        return "동일 OCCT 커널 검사 · 독립 교환 검수 미확립";
    }
    "외부 수신 도구와 보정 여부를 확인할 독립 검수 기록이 필요합니다."
}

/// @brief 누락값을 0으로 대체하지 않고 보고서의 원래 수치를 읽는다.
pub(super) fn number(value: &Value) -> String
{
    value.as_f64().filter(|number| number.is_finite())
        .map_or_else(|| "미기록".to_owned(), |number| number.to_string())
}

/// @brief 파일 생성, 재검수와 형상 판정의 실제 상태를 각각 전달한다.
fn summary(item: &Value) -> String
{
    let check = validation(item);
    let action = if item["operation_method"] == "export.verify"
    {
        "별도 재수신"
    }
    else
    {
        "게시 시 형상 확인"
    };
    let verdict = match check["status"].as_str()
    {
        Some("passed_same_kernel") => "동일 커널 통과",
        Some("failed") => "실패",
        _ => "통과 근거 미기록",
    };
    format!("{action} · {verdict} · 선형 허용차 {} mm", number(&check["linear_tolerance_mm"]))
}

/// @brief 긴 소수만 짧게 표시하되 작은 오차를 0으로 보이지 않게 한다.
fn measurement(value: &Value, details: bool) -> String
{
    let original = number(value);
    if details || original.len() <= 9
    {
        return original;
    }
    let Some(amount) = value.as_f64() else
    {
        return original;
    };
    if (0.001..1000.).contains(&amount.abs())
    {
        return format!("{amount:.5}");
    }
    format!("{amount:.2e}")
}

/// @brief 등록한 작업의 원본 해시와 재검수 입력을 구분한다.
/// @details 표의 열 제목부터 정투영까지 함께 보이도록 출처와 표를 분리한다.
pub(super) fn render(step: &StepView, item: &Value, details: bool, cx: &mut Context<Workspace>)
    -> (Div, Option<Stateful<Div>>)
{
    let check = validation(item);
    let result = &item["result"];
    let bodies = rows(&check["bodies"]);
    let entries = bodies.iter().enumerate().map(|(index, body)|
    {
        let title = body["label"].as_str().unwrap_or("원본 이름 미기록").to_owned();
        let solids = body["solid_count"].as_u64().map_or_else(|| "미기록".to_owned(), |count| count.to_string());
        (format!("output-step-measure-{index}"), vec![title, solids, measurement(&body["volume_mm3"], details),
            measurement(&body["max_bounds_error_mm"], details), measurement(&body["volume_error_mm3"], details)])
    }).collect();
    let digest = rows(&result["artifacts"]).iter().find(|artifact| artifact["role"] == "step")
        .and_then(|artifact| artifact["sha256"].as_str())
        .or_else(|| item["report"]["input"]["step_sha256"].as_str());
    let schema = result["step_schema"].as_str().unwrap_or("미기록");
    let summary = div().w_full().min_w_0().flex().flex_col().gap_2()
        .child(label("output-step-geometry-state", summary(item)))
        .child(label("output-step-schema", format!("원본 STEP 스키마 {schema}")))
        .when_some(digest, |panel, digest| panel.child(label("output-step-file-sha", format!("STEP SHA-256 {digest}"))))
        .when_some(result["original_job_id"].as_str(), |panel, job|
        {
            panel.child(label("output-step-original-job", format!("원래 게시 작업 {job}")))
        });
    if bodies.is_empty()
    {
        return (summary, None);
    }
    let precision = if details
    {
        "원본 수치"
    }
    else
    {
        "긴 수치는 반올림했습니다. 상세를 펼치면 원본 수치를 볼 수 있습니다."
    };
    let (table, selectable) = step.measurements(item, entries, cx);
    let summary = summary.child(label("output-step-precision", precision.to_owned()))
        .when(selectable, |panel| panel.child(label("output-step-table-guide",
            "몸체 이름 클릭 · 위아래 방향키로 이동 · Enter로 정투영 열기".to_owned())));
    (summary, Some(table))
}

#[cfg(test)]
mod tests
{
    use super::{independent, measurement, number, summary};
    use serde_json::json;

    /// @brief 오차를 반올림한 표에서 상세 원문으로 전환해도 원래 정밀도를 잃지 않는다.
    #[test]
    fn compact_body_values_keep_small_errors_distinct_from_zero()
    {
        let error = json!(6.938893903907228e-18);
        assert_eq!(measurement(&error, false), "6.94e-18");
        assert_eq!(measurement(&error, true), number(&error));
        assert_eq!(measurement(&json!(0.16437223392972725), false), "0.16437");
        assert_eq!(measurement(&json!(0), false), "0");
        assert_eq!(measurement(&json!(null), false), "미기록");
    }

    /// @brief 재수신 성공과 검수되지 않은 외부 수신을 서로 구별한다.
    #[test]
    fn a_second_occt_read_is_still_a_same_kernel_check()
    {
        let check = json!({"status":"passed_same_kernel","linear_tolerance_mm":1e-6,"kernel_independent":false});
        let publication = json!({"state":"completed","operation_method":"export.build","report":check});
        let reread = json!({"state":"completed","operation_method":"export.verify",
            "report":{"status":"generated_unverified","verification":check}});
        assert!(summary(&publication).contains("게시 시 형상 확인"));
        assert_eq!(summary(&reread), "별도 재수신 · 동일 커널 통과 · 선형 허용차 0.000001 mm");
        assert!(independent(&reread).contains("독립 교환 검수 미확립"));
        assert_eq!(number(&json!(null)), "미기록");
        assert_eq!(number(&json!(0)), "0");
    }
}
