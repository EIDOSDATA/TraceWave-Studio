//! @brief 실행 전 기준표에는 현재 초안의 수치를 표시하고 저장된 연구의 판정과 구별한다.

use super::{LOSS, PORT, RADIATION, StudyCriteria, Workspace, label};
use super::super::{section_title, table_with_spans};
use gpui::{Context, Div, FontWeight, div, prelude::*, rgb};

impl StudyCriteria
{
    /// @brief 같은 입력에서 최소 수준과 한계를 읽고, 조합 중인 문자는 확정한 수치로 표시하지 않는다.
    pub(super) fn overview(&self, cx: &Context<Workspace>) -> Div
    {
        let cell = |profile: usize, field: usize|
        {
            self.profiles[profile].fields[field].entered(cx).unwrap_or("조합 중").to_owned()
        };
        let levels = minimum(&cell(0, 0), &cell(1, 0));
        let data = [
            ("port", "포트", "복소 S11 차이", cell(0, 0), cell(0, 1), format!("공진 상대 이동 한도 {}", cell(0, 2))),
            ("radiation", "방사", "정규 패턴 차이", cell(1, 0), cell(1, 1), "같은 폐곡면과 각도".to_owned()),
            ("loss", "독립 손실", "인접 상대 변화", cell(2, 0), cell(2, 1), percentage(&cell(2, 1))),
            ("loss-floor", "작은 손실", "수용 전력 비율 바닥", cell(2, 0), cell(2, 2), "작은 분모의 영향 구분".to_owned()),
        ].into_iter().map(|(id, target, kind, count, limit, scope)|
        {
            (format!("grid-study-criterion-{id}"), vec![target.to_owned(), kind.to_owned(), count, limit, scope])
        }).collect();
        div().min_w_0().flex().flex_col().gap_2()
            .child(section_title("실행 전 판정 기준 검토").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(label("grid-study-criteria-minimum", levels))
            .child(table_with_spans("grid-study-criteria-overview", "초기 연구 판정 기준",
                &["대상", "기준 종류", "최소 수준", "한계", "범위"], &[2, 3, 2, 2, 4], data))
            .child(label("grid-study-criteria-scope",
                "독립 손실은 기준만 저장합니다. 네이티브 적분은 지원하지 않으며 과거 판정은 유지됩니다.".to_owned())
                .p_2().border_1().border_color(rgb(0xf1cb86)).bg(rgb(0xfff8e8)).text_color(rgb(0x804800)))
    }
}

/// @brief 네이티브 연구 판정과 같이 포트와 방사 중 큰 최소 수준을 사용한다.
fn minimum(port: &str, radiation: &str) -> String
{
    let port = PORT[0].parse(port).ok().and_then(|value| value.as_u64());
    let radiation = RADIATION[0].parse(radiation).ok().and_then(|value| value.as_u64());
    if let Some((port, radiation)) = port.zip(radiation)
    {
        let needed = port.max(radiation);
        if needed > 6
        {
            return format!("최소 {needed}수준은 한 연구의 최대 6수준을 넘어 격자 수렴을 확립할 수 없습니다.");
        }
        return format!("격자 판정에 최소 {needed}수준이 필요합니다. 포트와 방사 중 큰 값을 적용합니다.");
    }
    "포트와 방사의 최소 수준을 확인하십시오.".to_owned()
}

/// @brief 표의 비율 원문은 유지하고 옆 칸의 백분율만 읽기 쉽게 환산한다.
fn percentage(input: &str) -> String
{
    let Some(value) = LOSS[1].parse(input).ok().and_then(|value| value.as_f64()) else
    {
        return "비율 확인 필요".to_owned();
    };
    let percent = format!("{:.6}", value * 100.);
    let shown = percent.trim_end_matches('0').trim_end_matches('.');
    format!("백분율 {shown}%")
}

/// @brief 유효 범위를 입력과 같은 단위로 안내한다.
pub(super) fn help(index: usize) -> &'static str
{
    match index
    {
        0 => "최소 3수준 · 두 한도 모두 0보다 크게 입력합니다. 공진 이동 비율 0.01은 1%입니다.",
        1 => "최소 3~6수준 · 0보다 큰 값으로 지향성·이득은 3 dB, 나머지는 0.25까지 입력합니다. 이득과 실현 이득 중 큰 차이를 적용합니다. 결과의 수렴 연구에서 당시 방사 기준과 직접 표본을 대조할 수 있습니다.",
        _ => "최소 3~6수준 · 상대 변화 0.0001~0.1 · 비율 바닥 0.00000001~0.001",
    }
}

#[cfg(test)]
mod tests
{
    use super::{minimum, percentage};

    /// @brief 한쪽 값이 잘못되었을 때 유효한 다른 쪽만으로 판정 가능하다고 표시하지 않는다.
    #[test]
    fn preview_uses_both_minimums_without_clamping()
    {
        assert!(minimum("3", "5").contains("5수준"));
        assert!(minimum("4", "3").contains("4수준"));
        assert!(minimum("7", "3").contains("최대 6수준"));
        assert!(minimum("2", "3").contains("확인"));
        assert!(minimum("3", "조합 중").contains("확인"));
    }

    /// @brief 검증 기록의 수정값을 백분율로 읽고 허용 범위 밖의 값은 환산하지 않는다.
    #[test]
    fn percentage_uses_the_current_loss_limit()
    {
        assert_eq!(percentage("0.02"), "백분율 2%");
        assert_eq!(percentage("0.015"), "백분율 1.5%");
        assert_eq!(percentage("1e-4"), "백분율 0.01%");
        assert_eq!(percentage("0.1"), "백분율 10%");
        assert_eq!(percentage("0.1001"), "비율 확인 필요");
    }
}
