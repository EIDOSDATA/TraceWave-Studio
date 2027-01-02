//! @brief 문헌 후보의 입력, 기판 위 형상과 해석 전 진단을 분리해 표시한다.

mod commands;
mod evidence;
mod focus;

pub(super) use focus::Controls;

pub(super) use commands::Frame;
use commands::{Action, Request};
use super::{LiteratureView, Workspace, control, label, rows, section_title, string, targets::linked_target};
use crate::board_scene::comparison_with_additions;
use crate::workspace::control_frame_base;
use gpui::{Context, Div, KeyDownEvent, Pixels, Role, div, prelude::*, px, relative, rgb};
use serde_json::{Value, json};

/// @brief 선택한 목표의 고정 개정만 요청에 포함한다. 잘못된 선택은 무연결로 바꾸지 않는다.
pub(super) fn target_refs(targets: &Value, selected: Option<usize>) -> Option<Value>
{
    let Some(index) = selected else
    {
        return Some(json!([]));
    };
    let target = rows(targets).get(index)?;
    Some(json!([{"id":target["id"].as_str()?, "revision_id":target["revision_id"].as_str()?}]))
}

/// @brief 후보의 원문 치수와 입력한 값을 출처에 맞는 단위로 읽는다.
fn input_summary(card: &Value, input: &Value) -> Vec<String>
{
    rows(&card["input_fields"]).iter().filter_map(|field|
    {
        let key = string(&field["key"]);
        let value = &input["explicit_inputs"][key];
        let text = match value["source"].as_str()
        {
            Some("initial_estimate") => return None,
            Some("target_quarter_wave") =>
            {
                return Some(format!("{}   목표 개정의 자유공간 ¼파장으로 계산", string(&field["label"])));
            }
            Some("card") => format!("원문 {}", string(&card["reference_inputs"][key]["display_value"])),
            _ => format!("직접 입력 {}", string(&value["value"])),
        };
        Some(format!("{}   {text} {}", string(&field["label"]), string(&field["display_unit"])))
    }).collect()
}

/// @brief 설계 입력 검사와 도체 생성 가능 여부를 따로 판단한다.
fn diagnostics(review: &Value) -> String
{
    let checks = &review["input_checks"];
    let mut codes = Vec::new();
    for row in rows(&checks["diagnostics"])
    {
        let code = string(&row["code"]);
        if !codes.contains(&code)
        {
            codes.push(code);
        }
    }
    let count = checks["diagnostic_count"].as_u64().unwrap_or_default();
    if count == 0
    {
        return "해석 입력 진단 0건 · 해석 미수행 · 수렴과 실측 미검증".into();
    }
    format!("해석 입력 확인 필요 {count}건 · {} · 해석 미수행 · 수렴과 실측 미검증", codes.join(", "))
}

/// @brief 배율에 따른 한 논리 픽셀 이내의 오차는 제외하고, 검토 근거가 아래로 이어질 때만 이동 방법을 표시한다.
fn scroll_hint(maximum: Pixels) -> Option<&'static str>
{
    (maximum > px(1.)).then_some("Page Up · Page Down   Home · End")
}

/// @brief 적용 단추는 기본 틀 위에 배경과 키보드 초점·포인터 강조를 한 번만 지정한다.
fn apply_button() -> gpui::Stateful<Div>
{
    let title = "검토한 도체 적용";
    control_frame_base("literature-apply", title, 161).child(title)
        .w(gpui::rems(10.)).flex().justify_center().border_1()
        .bg(rgb(0x125ca5)).text_color(rgb(0xffffff)).border_color(rgb(0x125ca5))
        .hover(|style| style.bg(rgb(0x104c95)))
        .focus(|style| style.bg(rgb(0xdceaf8)).text_color(rgb(0x0b2545))
            .border_color(rgb(0x082a52)).underline())
}

impl LiteratureView
{
    /// @brief 검토 당시의 사본을 기준으로 입력과 실제 코어 도형을 같은 축척에서 대조한다.
    pub(super) fn render_review(
        &self, input: &Value, review: &Value, command: uuid::Uuid, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let request = Request { frame: self.review_frame, command };
        // 비교와 적용 단추의 접근성 요청도 검토 화면이 바뀔 때 함께 만료한다.
        let frame = self.review_frame.id();
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let layer = draft.binding.map(|i| string(&self.context["bindings"][i]["label"])).unwrap_or("미선택");
        let target = linked_target(&self.context["targets"], &input["target_refs"]);
        let linked = target.is_some();
        let target = target.unwrap_or_else(|| "연결한 목표의 ID 또는 개정이 다릅니다. 입력을 다시 검토하십시오.".into());
        let mut left = div().flex().flex_col().gap_2().min_w_0().w(relative(0.38))
            .child(section_title("검토한 입력"))
            .child(label("literature-review-layer", format!("도체층   {layer}")))
            .child(label("literature-review-target", format!("목표   {target}")));
        if let Some(i) = draft.recipe
        {
            let recipe = &card["seed_recipes"][i];
            left = left.child(label("literature-review-method", format!("조건부 초기 추정 · {}", super::captions::note(string(&recipe["label"])))))
                .child(label("literature-review-frequency", format!("주파수   {} GHz", string(&input["seed"]["frequency"]["value"]))))
                .child(label("literature-review-assumption", format!("사용자 가정   {}", string(&input["seed"]["assumption"]))));
        }
        else
        {
            left = left.child(label("literature-review-method", "명시 치수".into()));
        }
        left = left.children(input_summary(card, input).into_iter().enumerate().map(|(index, line)|
        {
            label(format!("literature-review-input-{index}"), line)
        })).child(div().p_2().bg(rgb(0xfff5e5)).child(label("literature-review-conditions",
            "실제 물성·접지·급전 조건은 별도로 확인하십시오. 기판·접지·포트를 자동 생성하지 않습니다.".into())));
        let mut right = div().flex().flex_col().flex_1().min_w_0().gap_2();
        let allowed = linked && review["can_apply"] == true;
        if allowed
        {
            let generated = rows(&review["generated_ids"]["geometry"]);
            let count = generated.len();
            let drawing = comparison_with_additions(
                &self.before, &review["scene"], self.review_frame.before(), "literature-candidate-scene", generated,
            );
            let heading = if self.review_frame.before() { "적용 전 기판" } else { "후보를 배치한 기판" };
            right = right.child(section_title(heading)).child(drawing);
            let estimate = &review["initial_estimate"];
            if let Some(length) = estimate["length"]["value_si"].as_f64()
            {
                if let Some(original) = estimate["source_rounded_length_mm"].as_f64()
                {
                    right = right.child(label("literature-reference-length", format!("원문 길이   {original} mm · 반올림 보존")));
                }
                right = right.child(label("literature-estimate", format!("계산 길이   {:.7} mm · 초기 추정", length * 1000.)));
            }
            right = right.child(label("literature-review-count", format!("생성할 도체 {count}개 · 미적용")))
                .child(label("literature-review-checks", diagnostics(review)));
        }
        else
        {
            right = right.child(section_title("입력 확인 필요 · 적용 불가"))
                .child(self.review_issues(review))
                .when_some(self.input_correction(review), |panel, correction|
                {
                    panel.child(label("literature-review-correction", correction.hint().to_owned())
                        .p_2().bg(rgb(0xe7f1ff)).text_color(rgb(0x20344c)))
                });
        }
        let (status, background, foreground) = match (allowed, self.review_frame.before())
        {
            (true, false) => ("입력과 후보가 일치합니다. 적용 전입니다.", 0xe7f1ff, 0x104c95),
            (true, true) => ("적용 전 기판입니다. 후보 형상 보기로 돌아가세요.", 0xfff6e8, 0x85400d),
            (false, _) => ("적용 불가 · 입력을 수정한 뒤 다시 검토하세요.", 0xfff6e8, 0x85400d),
        };
        let toggle = if self.review_frame.before() { "후보 형상 보기" } else { "적용 전 보기" };
        let scroll = self.review_controls.scroll.clone();
        let hint = scroll_hint(scroll.max_offset().y);
        let detail = div().flex().flex_col().gap_3()
            .child(div().flex().gap_3().child(left).child(right))
            .child(self.evidence(review, allowed));
        div().flex().flex_col().flex_1().min_h_0().p_3().gap_2()
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, _, cx|
            {
                if !event.keystroke.modifiers.modified()
                    && let Some(view) = &workspace.literature
                    && view.review_frame == request.frame
                    && crate::list_navigation::scroll_detail(&view.review_controls.scroll, &event.keystroke.key)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            // @brief 검토 근거까지 내려가도 비교 단추와 키보드 초점은 제목 옆에 남긴다.
            .child(div().id(format!("literature-comparison-{frame}")).flex().items_center().gap_2()
                .child(section_title(format!("후보 검토 · {}", super::captions::title(card))).flex_1().min_w_0())
                .when(allowed, |bar| bar.child(request.bind(control("literature-compare", toggle, 150)
                    .flex_none().track_focus(&self.review_controls.compare), Action::Compare, cx))))
            .child(div().flex().flex_wrap().items_center().gap_x_2().px_2().py_1().bg(rgb(background))
                .child(label("literature-review-status", status.to_owned()).role(Role::Status).aria_label(status)
                    .min_w_0().flex_grow(1.).text_color(rgb(foreground)))
                .when_some(hint, |row, text| row.child(label("literature-review-navigation", text.to_owned())
                    .text_xs().text_color(rgb(foreground)))))
            .child(div().on_children_prepainted(move |_, window, _|
                {
                    if hint != scroll_hint(scroll.max_offset().y)
                    {
                        window.on_next_frame(|window, _| window.refresh());
                    }
                })
                .id("literature-review-scroll").accessibility_id("literature-review-scroll")
                .role(Role::Group).aria_label("목표와 검토한 입력 및 기판 도형")
                .overflow_y_scroll().track_scroll(&self.review_controls.scroll).min_h_0().flex_1().child(detail))
            .when_some(self.error.as_ref(), |p, message| p.child(div().id("literature-apply-error")
                .role(Role::Alert).aria_label(message.clone()).child(message.clone())))
            .child(div().id(format!("literature-review-actions-{frame}")).flex().flex_wrap().gap_2().items_center()
                .child(request.bind(control("literature-back-to-input", "입력 수정", 158)
                    .track_focus(&self.review_controls.edit), Action::Edit, cx))
                .child(request.bind(control("literature-close", "설계로 돌아가기", 159)
                    .track_focus(&self.review_controls.close), Action::Close, cx))
                .child(request.bind(control("literature-refresh", "다시 미리보기", 160)
                    .track_focus(&self.review_focus).ml_auto(), Action::Refresh, cx))
                .when(allowed && !self.review_frame.before(), |bar|
                {
                    bar.child(request.bind(apply_button().track_focus(&self.review_controls.apply), Action::Apply, cx))
                })
                .when(allowed && self.review_frame.before(), |bar|
                {
                    bar.child(label("literature-apply-paused", "비교 중 · 적용 보류".to_owned())
                        .w(gpui::rems(10.)).flex().justify_center())
                }))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 창을 키우면 키 안내를 거두고 실제로 넘치는 검토에서는 양 끝과 쪽 이동을 함께 알려 준다.
    #[test]
    fn review_navigation_tracks_visible_overflow()
    {
        assert_eq!(scroll_hint(px(0.)), None);
        assert_eq!(scroll_hint(px(1.)), None);
        let hint = scroll_hint(px(2.)).unwrap();
        for key in ["Page Up", "Page Down", "Home", "End"]
        {
            assert!(hint.contains(key));
        }
    }

    /// @brief GPUI는 강조 방식을 중복 등록하면 처음 적용 단추를 만들 때 중단한다.
    #[test]
    fn candidate_apply_button_builds_with_one_hover_and_focus_style()
    {
        let _button = apply_button();
    }

    /// @brief 선택한 목표의 이름이나 표시 정보가 공개 참조 형식에 섞이지 않는지 확인한다.
    #[test]
    fn fixed_target_reference()
    {
        let targets = json!([{"id":"a","revision_id":"b","name":"대역"}]);
        assert_eq!(target_refs(&targets, None), Some(json!([])));
        assert_eq!(target_refs(&targets, Some(0)), Some(json!([{"id":"a","revision_id":"b"}])));
        assert_eq!(target_refs(&targets, Some(1)), None);
    }

    /// @brief 해석용 차단 진단은 전체 건수를 보존하고 반복 코드는 한 번 표시한다.
    #[test]
    fn blocked_input_is_not_a_geometry_error()
    {
        let text = diagnostics(&json!({"can_apply":true, "input_checks":{"diagnostic_count":5,
            "diagnostics":[{"code":"E_PORT"},{"code":"E_PORT"},{"code":"E_MATERIAL_UNKNOWN"}]}}));
        assert!(text.contains("5건") && text.contains("해석 미수행"));
        assert_eq!(text.matches("E_PORT").count(), 1);
    }
}
