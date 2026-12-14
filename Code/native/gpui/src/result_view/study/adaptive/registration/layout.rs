//! @brief 검증한 단면과 바꿀 예산을 나란히 두고, 입력과 최종 등록을 구분한다.

use super::{Draft, FIELDS, Review, Workspace, actions::Action, control, region_text};
use crate::workspace::{control_frame_base, label, section_title};
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Pixels, Role, Stateful, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 한 단계에 하나뿐인 주 동작에 진한 배경과 키보드 테두리를 준다.
pub(super) fn primary(id: &'static str, title: &'static str) -> Stateful<Div>
{
    control_frame_base(id, title, 52).child(title).px_4().py_2().border_1()
        .border_color(rgb(0x125ca5)).bg(rgb(0x125ca5)).text_color(rgb(0xffffff))
        .hover(|style| style.bg(rgb(0x104c95)))
        .focus(|style| style.bg(rgb(0x083c78)).border_color(rgb(0x082a52)))
}

/// @brief 같은 제목과 간격으로 기준 자료와 편집할 값을 구획한다.
fn card(title: &'static str) -> Div
{
    div().min_w_0().flex().flex_col().gap_3().p_4().border_1().rounded(px(6.))
        .border_color(rgb(0xcbd7e3)).bg(rgb(0xffffff)).child(section_title(title))
}

impl Draft
{
    /// @brief 현재 설계와 과거 설계의 구별을 등록 직전까지 유지한다.
    fn source_card(&self) -> Div
    {
        let past = self.seed["source_revision"] != self.seed["expected_revision"];
        let revision = if past
        {
            "과거 설계 개정"
        }
        else
        {
            "현재 설계 개정"
        };
        let text = |value: &Value| value.as_str().unwrap_or("미기록").to_owned();
        let memory = self.seed["source_memory_bytes"].as_u64().map(|bytes|
        {
            format!("기준 격자 예상 메모리  {} MiB", bytes.div_ceil(1024 * 1024))
        });
        card("기준 전계").child(text(&self.seed["name"]))
            .child(div().flex().flex_col().gap_1().p_3().bg(rgb(0xedf4fb)).rounded(px(4.))
                .child(label("study-new-region", region_text(&self.seed["physical_region"])).text_color(rgb(0x183e66))))
            .when_some(memory, |card, estimate| card.child(label("study-new-estimate", estimate)))
            .child(label("study-new-origin", format!("{revision}  {}", text(&self.seed["source_revision"]))))
            .child(label("study-new-run", format!("기준 실행  {}", text(&self.seed["source"]["artifact_id"]))))
            .child(label("study-new-scope", "같은 전계 단면을 사용합니다. 원래 연구와 현재 편집값은 그대로 유지됩니다.".into()))
    }

    /// @brief 가로 공간이 부족할 때는 입력 순서대로 한 줄에 한 칸씩 표시한다.
    fn editor(&self, narrow: bool) -> Div
    {
        let mut body = card("이름과 반복 예산");
        for indices in [&[0][..], &[1, 2], &[3], &[4, 5]]
        {
            let mut row = div().w_full().flex().gap_3();
            for index in indices
            {
                if narrow
                {
                    body = body.child(div().w_full().flex().child(self.inputs[*index].render()));
                }
                else
                {
                    row = row.child(self.inputs[*index].render());
                }
            }
            if !narrow
            {
                body = body.child(row);
            }
        }
        body.child(label("study-new-range", "메모리 128~16384 MiB · 분율과 복소 S11 차이 한도는 0 초과 2 이하".into()))
    }

    /// @brief 사용자가 확인할 수치를 단위와 함께 이전 연구 옆에 놓는다.
    fn comparison(&self, review: &Review) -> Div
    {
        let mut body = card("등록할 연구").child(review.values.name.clone());
        let heading = div().flex().gap_1().py_2().text_sm().text_color(rgb(0x425970)).bg(rgb(0xf0f5fa))
            .child(div().flex_1().pl_2().child("예산 항목"))
            .child(div().w(px(86.)).child("기존"))
            .child(div().w(px(86.)).child("새 연구"));
        body = body.child(heading);
        for (i, (_, caption, key)) in FIELDS.iter().enumerate().skip(1)
        {
            let previous = &self.seed["limits"][*key];
            let next = &review.values.limits[*key];
            let value = |item: &Value| item.as_f64().map_or_else(|| item.to_string(), |v| v.to_string());
            let changed = previous.as_f64() != next.as_f64();
            let caption = if i == 3
            {
                "메모리 상한 · MiB"
            }
            else
            {
                caption.split(" · ").next().unwrap_or(caption)
            };
            let summary = format!("{caption} · 기존 {} · 새 연구 {}", value(previous), value(next));
            body = body.child(div().id(format!("study-new-row-{i}")).role(Role::Label).aria_label(summary)
                .flex().gap_1().text_sm().border_b_1().border_color(rgb(0xd6e1ec)).pb_2()
                .child(div().pl_2().flex_1().child(caption))
                .child(div().w(px(86.)).child(value(previous)))
                .child(div().w(px(86.)).when(changed, |cell| cell.text_color(rgb(0x095399)))
                    .child(value(next))));
        }
        body.child(label("study-new-ready", "새 연구를 준비 상태로 등록합니다. 해석은 별도로 시작합니다.".into()))
    }

    /// @brief 이동할 때마다 해당 단계의 단추만 접근성 트리에 남긴다.
    fn controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let frame = self.frame;
        let mut add = |button: Stateful<Div>, handle: &FocusHandle, action: Action|
        {
            Workspace::study_button(button.track_focus(handle), cx, move |workspace, window, cx|
            {
                action.dispatch(frame, workspace, window, cx);
            })
        };
        let row = div().w_full().flex().flex_wrap().items_center().justify_end().gap_2();
        if self.closing.is_some()
        {
            return row.child(add(control("study-new-stay", "계속 편집", 53), &self.stay, Action::Stay))
                .child(add(control("study-new-discard", "초안 버리기", 54), &self.discard, Action::Discard));
        }
        let row = row.child(add(control("study-new-cancel", "취소", 50), &self.cancel, Action::Cancel));
        if self.review.is_some()
        {
            row.child(add(control("study-new-edit", "입력 수정", 51), &self.edit, Action::Edit))
                .child(add(primary("study-new-publish", "새 연구 등록"), &self.confirm, Action::Publish))
        }
        else
        {
            row.child(add(primary("study-new-review", "예산 검토"), &self.confirm, Action::Review))
        }
    }

    /// @brief 입력 내용만 스크롤하고 오류 안내와 다음 동작은 고정한다.
    pub(super) fn render(&self, width: Pixels, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let frame = self.frame;
        let compact = width < px(790.);
        let root = div().id("study-new-panel").accessibility_id("study-new-panel").role(Role::Group)
            .aria_label("새 전계 연구").w_full().flex().flex_col().flex_1().min_h_0().items_center()
            .bg(rgb(0xe8eef5)).text_color(rgb(0x20344c)).p_3()
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    Action::Escape.dispatch(frame, workspace, window, cx);
                }
            }));
        if let Some(exit) = self.closing
        {
            let prompt = if exit
            {
                "새 연구 입력을 버리고 창을 닫을까요?"
            }
            else
            {
                "새 연구 입력을 버리고 이전 연구로 돌아갈까요?"
            };
            return root.justify_center().child(card("편집 중인 새 연구").w_full().max_w(px(560.))
                .child(prompt).child(self.controls(cx)));
        }
        let (phase, content) = if let Some(review) = &self.review
        {
            ("2단계 · 등록 검토", self.comparison(review))
        }
        else
        {
            ("1단계 · 예산 입력", self.editor(width < px(520.)))
        };
        let body = div().w_full().flex().gap_3().items_start().when(compact, |area| area.flex_col())
            .child(self.source_card().when(compact, |card| card.w_full()).when(!compact, |card| card.w(px(310.)).flex_none()))
            .child(content.when(compact, |card| card.w_full()).when(!compact, |card| card.flex_1()));
        let footer = div().w_full().flex_none().flex().flex_col().gap_2().p_3().bg(rgb(0xffffff))
            .border_t_1().border_color(rgb(0xcbd7e3)).when_some(self.error.clone(), |bar, message|
            {
                let visible = message.split_once(' ').filter(|(code, _)| code.starts_with("E_"))
                    .map_or(message.as_str(), |(_, rest)| rest);
                let hint = if visible.contains("첫 격자의 예상 메모리")
                {
                    format!("{visible} 입력 수정에서 메모리 상한을 높이세요.")
                }
                else
                {
                    visible.to_owned()
                };
                let alert = div().id("study-new-error").accessibility_id("study-new-error").role(Role::Alert)
                    .aria_label(hint.clone()).text_color(rgb(0x932d19)).child(hint);
                bar.child(crate::tool_icons::hint(alert, "등록 진단", &message, None))
            }).child(self.controls(cx));
        root.justify_center().child(div().w_full().max_w(px(1120.)).max_h(px(734.)).flex().flex_col().flex_1().min_h_0()
            .bg(rgb(0xf4f7fb)).border_1().border_color(rgb(0xc3d3e3)).rounded(px(6.))
            .child(div().flex_none().flex().items_center().justify_between().flex_wrap().gap_2()
                .bg(rgb(0xdbe9f7)).px_4().py_3().child(section_title("새 전계 연구")).child(phase))
            .child(div().id("study-new-scroll").accessibility_id("study-new-scroll").role(Role::Group)
                .aria_label("기준 전계와 반복 예산").track_scroll(&self.scroll).overflow_y_scroll()
                .w_full().flex_1().min_h_0().p_3().child(body))
            .child(footer))
    }
}
