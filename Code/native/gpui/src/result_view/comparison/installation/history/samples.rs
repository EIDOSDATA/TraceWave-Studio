//! @brief 방사 주파수의 정확한 복소 표본과 각 실행의 회로망 표본 탐색을 구분한다.

use super::{ComparisonView, Record, Selection, Value, Workspace, readings, status};
use gpui::{Context, Div, div, prelude::*, rgb};

/// @brief 비교표에서 지정한 포트 대응을 유지한다. 대응이 없으면 각 실행의 첫 반사를 명시한다.
pub(super) fn channel(selected: [usize; 2], order: &[usize], side: usize) -> [usize; 2]
{
    if order.is_empty()
    {
        return [0, 0];
    }
    if side == 1
    {
        return selected.map(|index| order[index]);
    }
    selected
}

/// @brief 직접 표본을 요청한 경우와 정확한 방사 주파수에서 조회한 경우를 분리한다.
pub(super) fn verified(data: &Value, direct: Option<usize>, hz: Option<f64>) -> Result<(Value, f64), String>
{
    if let Some(index) = direct
    {
        let point = &data["page"]["samples"][0];
        if point["index"].as_u64() == Some(index as u64) && let Some(frequency) = point["frequency_hz"].as_f64()
        {
            return Ok((point.clone(), frequency));
        }
    }
    else if let Some(frequency) = hz
    {
        let point = &data["point"];
        if (data["found"] == false && point.is_null())
            || (data["found"] == true && point["frequency_hz"].as_f64() == Some(frequency))
        {
            return Ok((point.clone(), frequency));
        }
    }
    Err("선택한 위치 또는 주파수와 회로망 기록이 다릅니다.".to_owned())
}

fn complex(point: &Value) -> String
{
    if point.is_null()
    {
        return "같은 주파수의 복소 표본이 없습니다.".to_owned();
    }
    let (Some(real), Some(imag)) = (point["real"].as_f64(), point["imag"].as_f64()) else
    {
        return "기록된 행에 유효한 복소 값이 없습니다.".to_owned();
    };
    format!("{real} {imag:+}j")
}

impl ComparisonView
{
    /// @brief 공통 주파수에 기록이 없으면 별도 명령으로만 원래 회로망의 첫 표본을 연다.
    pub(super) fn history_sample(&self, record: &Record, common: bool, cx: &mut Context<Workspace>) -> Div
    {
        let selected = self.installation.history.selection;
        let side = ["A", "B"][selected.side];
        let [row, column] = record.channel.map(|index| index + 1);
        let mode = if selected.direct.is_some()
        {
            "회로망 직접 탐색"
        }
        else
        {
            "방사 주파수 대조"
        };
        let frequency = readings::frequency_label(record.frequency);
        let title = format!("{side} · S{row}{column} · {frequency} · {mode}");
        let digest = self.original[selected.side]["pin"]["dataset_sha256"].as_str().unwrap_or("미정");
        let mut actions = div().flex().items_center().flex_wrap().gap_1();
        if let Some(index) = selected.direct
        {
            for (slot, (id, label, target)) in [
                ("installation-history-prev", "이전 표본", index.checked_sub(1)),
                ("installation-history-next", "다음 표본", (index + 1 < record.count).then_some(index + 1)),
            ].into_iter().enumerate()
            {
                if let Some(target) = target
                {
                    let focus = if target == 0 || target + 1 == record.count
                    {
                        5 - slot
                    }
                    else
                    {
                        4 + slot
                    };
                    let request = Selection { direct: Some(target), page: None, ..selected };
                    actions = actions.child(self.history_button(id, label, 4 + slot, request, focus, cx));
                }
            }
            actions = actions.child(status("installation-history-sample-index",
                format!("{}번 · 총 {}개", index + 1, record.count)));
        }
        if common
        {
            let (label, direct) = if selected.direct.is_some()
            {
                ("방사 주파수로", None)
            }
            else
            {
                ("회로망 첫 표본", Some(0))
            };
            let request = Selection { direct, page: None, ..selected };
            actions = div().flex().items_center().flex_wrap().gap_1()
                .child(self.history_button("installation-history-mode", label, 3, request, 3, cx)).child(actions);
        }
        div().w_full().min_w_0().flex().flex_col().gap_1().p_2().bg(rgb(0xf4f7fb))
            .child(status("installation-history-channel", title).text_color(rgb(0x20344c)))
            .child(status("installation-history-value", complex(&record.point)))
            .child(status("installation-history-digest", format!("복소 자료 지문 {digest}")).text_xs())
            .child(actions)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 1 Hz 차이가 나는 주파수나 요청과 다른 순번의 응답을 사용하지 않는다.
    #[test]
    fn matches_only_the_requested_record()
    {
        let mut data = json!({"found":true,"point":{"frequency_hz":2500000001.}});
        assert!(verified(&data, None, Some(2.5e9)).is_err());
        data = json!({"found":false,"point":null});
        assert!(verified(&data, None, Some(2.5e9)).unwrap().0.is_null());
        data = json!({"page":{"samples":[{"frequency_hz":2.5e9,"index":1}]}});
        assert!(verified(&data, Some(0), None).is_err());
        assert_eq!(verified(&data, Some(1), None).unwrap().1, 2.5e9);
        assert_eq!(channel([1, 0], &[1, 0], 1), [0, 1]);
        assert_eq!(complex(&json!({"real":0.,"imag":-0.25})), "0 -0.25j");
    }
}
