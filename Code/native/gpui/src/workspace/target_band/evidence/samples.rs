//! @brief 실제 개정과 자료 해시, S11의 실수·허수·크기와 판정 범위를 이전 결과 패널에 표시한다.

use super::{
    Evidence, Value, Workspace, alert, focus::command, label, navigation_control, results::{Change, Original, step},
    rows, section_title, text,
};
use gpui::{Context, Div, Role, div, prelude::*, rgb};

impl Evidence
{
    /// @brief 선택 목표의 설정과 별도로 완료 실행이나 저장 회로망의 당시 입력을 탐색한다.
    pub(super) fn results(&self, cx: &mut Context<Workspace>) -> Div
    {
        let view = &self.result;
        let mut bar = div().flex().flex_wrap().gap_1();
        for (index, id, title) in [
            (0, "target-history-solvers", "완료 해석"),
            (1, "target-history-networks", "등록 회로망"),
        ]
        {
            let network = index == 1;
            let button = navigation_control(id, title, 142 + index as isize, view.network == network);
            bar = bar.child(self.focus.scopes[index].track(command(button, self, cx, move |workspace, _, _|
            {
                workspace.target_band.as_mut()?.evidence.as_mut()?.select_result(&workspace.project, Change::Source(network))
            })));
        }
        let mut panel = div().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd5deea))
            .child(section_title("보존한 S11 결과").text_sm()).child(bar);
        if view.count > 0
        {
            panel = panel.child(label("target-history-result-name", format!("{}번 · 총 {}개 · {}",
                view.index + 1, view.count, view.caption))).child(self.browse(false, view.index, view.count, cx));
        }
        match &view.original
        {
            Err(error) => panel.child(alert("target-history-result-error", error)),
            Ok(None) => panel.child(label("target-history-result-empty", "이 목록에 등록한 결과가 없습니다.".to_owned())),
            Ok(Some(original)) =>
            {
                panel = panel.child(render_samples(original));
                if let Some((index, count)) = view.pages()
                    && count > 1
                {
                    panel = panel.child(self.browse(true, index, count, cx));
                }
                panel
            }
        }
    }

    /// @brief 다른 해석으로 이동할 때와 동일 해석의 다음 표본을 읽을 때를 구분한다.
    fn browse(&self, pages: bool, position: usize, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let mut buttons = div().flex().flex_wrap().gap_1();
        for (index, next) in [false, true].into_iter().enumerate()
        {
            if step(position, count, next).is_none()
            {
                continue;
            }
            let (id, title) = match (pages, next)
            {
                (false, false) => ("target-history-result-prev", "이전 결과"),
                (false, true) => ("target-history-result-next", "다음 결과"),
                (true, false) => ("target-history-s11-prev", "이전 5점"),
                (true, true) => ("target-history-s11-next", "다음 5점"),
            };
            let (targets, change) = match pages
            {
                true => (&self.focus.pages, Change::Page(next)),
                false => (&self.focus.entries, Change::Entry(next)),
            };
            let button = super::control(id, title, 144 + index as isize);
            let mode = self.result.network;
            let source = self.result.index;
            buttons = buttons.child(targets[index].track(command(button, self, cx, move |workspace, _, _|
            {
                let view = workspace.target_band.as_mut()?.evidence.as_mut()?;
                if view.result.network != mode || view.result.index != source
                    || (pages && view.result.pages() != Some((position, count)))
                {
                    return None;
                }
                view.select_result(&workspace.project, change)
            })));
        }
        buttons
    }
}

/// @brief 로그 크기가 없는 경우 실수 0, 음의 무한대와 미기록 상태를 각각 표시한다.
pub(super) fn sample(row: &Value) -> String
{
    let hz = row["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(), |hz| format!("{hz} Hz"));
    let complex = match (row["real"].as_f64(), row["imag"].as_f64())
    {
        (Some(real), Some(imag)) => format!("{real:.12} {imag:+.12}j"),
        _ => "복소 성분 미기록".to_owned(),
    };
    let db = match row["magnitude_db"].as_f64()
    {
        Some(value) => format!("{value:.8} dB"),
        None if row["magnitude_db_state"] == "negative_infinity" => "−∞ dB".to_owned(),
        None => "크기 미정".to_owned(),
    };
    let state = match row["status"].as_str()
    {
        Some("valid") => "기록",
        Some("singular") => "특이값",
        Some("ill_conditioned") => "조건 불량",
        Some("nonfinite") => "유한값 없음",
        Some("outside_validity") => "유효 범위 밖",
        Some("unsupported") => "미지원",
        _ => "미기록",
    };
    format!("{hz} · {state} · {db}\n{complex}")
}

/// @brief 긴 식별자와 복소수의 지수가 좁은 속성 패널에서도 가려지지 않게 줄을 나눈다.
fn render_samples(original: &Original) -> Div
{
    let detail = &original.detail;
    let page = &original.samples;
    let first = page["offset"].as_u64().unwrap_or_default() as usize;
    let entries = rows(&page["samples"]);
    let source = &detail["source"];
    let id = source["artifact_id"].as_str().or_else(|| source["dataset_id"].as_str()).unwrap_or("미정");
    let revision = text(&detail["source_revision"]["id"]);
    let digest = text(&detail["pin"]["dataset_sha256"]);
    let scope = match detail["is_current_design"].as_bool()
    {
        Some(true) => "현재 설계",
        Some(false) => "과거 설계",
        None => "개정 미정",
    };
    div().min_w_0().flex().flex_col().gap_1()
        .child(label("target-history-result-id", format!("원본 {id}")))
        .child(label("target-history-result-revision", format!("입력 개정 {revision} · {scope}")))
        .child(label("target-history-result-digest", format!("자료 SHA-256 {digest}")))
        .child(label("target-history-result-link", original.association.clone()).p_1().bg(rgb(0xfff6e8)))
        .child(label("target-history-s11-range", format!("S11 · {}~{}번 · 총 {}개", first + 1, first + entries.len(), page["total"])))
        .child(div().id("target-history-s11").accessibility_id("target-history-s11").role(Role::Group)
            .aria_label("원본의 S11 주파수와 복소 성분").flex().flex_col()
            .children(entries.iter().enumerate().map(|(index, row)|
            {
                let id = format!("target-history-s11-{}", first + index);
                let value = sample(row);
                label(id, value.clone()).aria_label(value).p_1().when(index % 2 == 0, |row| row.bg(rgb(0xf4f7fb)))
            })))
}
