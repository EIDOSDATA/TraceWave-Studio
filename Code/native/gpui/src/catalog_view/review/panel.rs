//! @brief 초안 채택, 목적별 입력 상태와 별도 검증 범위를 같은 후보에서 읽도록 배치한다.

use super::diagnostics::Field;
use super::{CatalogView, Checks, ProjectReview, label, review_status, section_title};
use crate::catalog_view::{Destination, ReviewEditor, ReviewId};
use crate::workspace::{control, named_control};
use gpui::{Context, Div, div, prelude::*, rgb};

/// @brief 검토 당시의 해시와 명령을 함께 확인해 이전 화면의 요청으로 새 후보를 적용하지 않는다.
fn current(view: &CatalogView, id: ReviewId, hash: &str) -> bool
{
    id.current(view) && view.review.as_ref().is_some_and(|review| review.candidate["preview_hash"] == hash)
}

/// @brief 재료와 적층 모두 현재 검토의 채택 단추에서만 프로젝트 변경을 요청한다.
pub(in crate::catalog_view) fn apply_button(
    id: ReviewId, hash: &str, cx: &mut Context<CatalogView>,
) -> gpui::Stateful<Div>
{
    let hash = hash.to_owned();
    control("catalog-apply-project", "검토한 후보 채택", 20)
        .on_click(cx.listener(move |view, _, window, cx|
        {
            if current(view, id, &hash)
            {
                view.request(Destination::Apply, window, cx);
            }
        }))
}

/// @brief 채택 단추는 코어의 허용 판정만 따르고 전자기 입력이 남아 있어도 수치와 별도 검증을 표시한다.
pub(super) fn summary(
    review: &ProjectReview, checks: &Checks, show_controls: bool, cx: &mut Context<CatalogView>,
) -> Div
{
    let candidate = &review.candidate;
    let can_apply = candidate["can_apply"] == true;
    let id = review.id;
    let mut status = div().flex().flex_wrap().items_center().justify_between().gap_1().px_2().py_1()
        .bg(rgb(0xe4f3eb)).when(!can_apply, |line| line.bg(rgb(0xffefed)))
        .child(label("catalog-review-status", format!("초안 {}", review_status(candidate)))
            .text_color(rgb(0x145236)).when(!can_apply, |text| text.text_color(rgb(0x952219))));
    let mut inputs = div().flex().flex_wrap().items_center().justify_between().gap_1()
        .child(label("catalog-review-inputs", format!("입력 검사 · {}", checks.summary)));
    if show_controls && let Some(hash) = candidate["preview_hash"].as_str()
    {
        if can_apply
        {
            status = status.child(apply_button(id, hash, cx)
                .when_some(review.comparison.as_ref(), |button, table| button.track_focus(&table.apply.focus))
                .bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce)));
        }
        if let Some((index, field)) = checks.first_edit()
            && let Some(name) = candidate["candidate_layers"][index]["name"].as_str()
        {
            let hash = hash.to_owned();
            let title = format!("{name} {} 설정", field.name());
            inputs = inputs.child(named_control("catalog-review-fix", title, 19)
                .when_some(review.comparison.as_ref(), |button, table| button.track_focus(&table.fix.focus))
                .bg(rgb(0xfff6e8)).text_color(rgb(0x784000)).border_color(rgb(0xa66116))
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if !current(view, id, &hash)
                    {
                        return;
                    }
                    view.edit_layer(index, window, cx);
                    if field == Field::Material && let Some(ReviewEditor::Layer(editor)) = &view.editor
                    {
                        editor.focus_material(window, cx);
                    }
                })));
        }
    }
    div().flex().flex_col().gap_1().min_w_0()
        .child(status)
        .child(inputs)
        .child(label("catalog-review-readiness",
            "CAD 생성과 해석 실행, 제작 가능 여부와 RF 성능은 별도로 검증하세요.".to_owned())
            .text_color(rgb(0x784000)).bg(rgb(0xfff6e8)).px_2().py_1())
}

/// @brief 후보를 채택하는 데 필요한 수정과 각 목적의 입력 보완을 서로 다른 구역에 둔다.
pub(super) fn details(checks: &Checks) -> Div
{
    let mut panel = div().flex().flex_col().gap_1().border_t_1().border_color(rgb(0xd0d8e3))
        .pt_1().child(section_title("목적별 입력 진단"));
    for (index, item) in checks.details.iter().enumerate()
    {
        panel = panel.child(label(format!("catalog-review-diagnostic-{index}"), item.text.clone()));
    }
    for (index, message) in checks.remaining.iter().enumerate()
    {
        panel = panel.child(label(format!("catalog-review-more-{index}"), message.clone()));
    }
    panel
}
