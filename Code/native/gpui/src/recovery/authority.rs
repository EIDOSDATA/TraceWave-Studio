//! @brief 응답이 없을 때 원래 입력을 유지하면서 프로젝트의 확인된 기록만 읽는다.

use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::DesktopRequestSource;
use uuid::Uuid;

use crate::note::Note;
use super::{Studio, control, label, section_title};

mod controls;
mod lookup;
mod report;

/// @brief 원래 요청의 두 필드를 입력 순서와 공백까지 유지한다.
#[derive(Clone, PartialEq, Eq)]
enum Input
{
    Identity(String),
    Key(String, String),
}

/// @brief 조회를 연 프로젝트의 표시값과 이후 요청에 사용할 읽기 전용 원본을 함께 보관한다.
pub(crate) struct ReceiptProject
{
    pub(crate) source: DesktopRequestSource,
    pub(crate) name: gpui::SharedString,
    pub(crate) saved: Uuid,
}

impl ReceiptProject
{
    /// @brief 조회 결과의 현재 등록 개정과 구분되도록 창을 열었을 때의 저장본임을 명시한다.
    fn heading(&self) -> Div
    {
        let (caption, full) = crate::workspace::saved_caption(self.saved);
        let name = div().id("edit-authority-name").accessibility_id("edit-authority-name")
            .role(Role::Label).aria_value(self.name.clone()).min_w_0().truncate()
            .font_weight(gpui::FontWeight::SEMIBOLD).child(self.name.clone());
        let saved = div().id("edit-authority-opened-saved").accessibility_id("edit-authority-opened-saved")
            .role(Role::Label).aria_value(format!("조회 시작 시 {full}"))
            .flex_none().text_xs().text_color(rgb(0x51637b))
            .child(format!("조회 시작 시 {caption}"));
        div().flex_none().min_w_0().flex().items_center().gap_2().child(name).child(saved)
    }
}

/// @brief 조회 대상과 복귀 위치를 고정해 열린 작업과 복구 검토에서 같은 확인 절차를 쓴다.
pub(crate) struct EditAuthority
{
    controls: controls::Controls,
    project: ReceiptProject,
    return_focus: FocusHandle,
    query: Entity<Note>,
    epoch: Entity<Note>,
    key: Entity<Note>,
    by_key: bool,
    key_hidden: bool,
    read: FocusHandle,
    status: FocusHandle,
    scroll: gpui::ScrollHandle,
    pending: Option<Uuid>,
    submitted: Option<Input>,
    result: Option<Result<Value, String>>,
    _observers: Vec<Subscription>,
}

impl EditAuthority
{
    /// @brief 원래 요청 키는 결과나 진단 문구에 노출하지 않는다.
    fn input(&self, cx: &Context<Studio>) -> Option<Input>
    {
        if self.by_key
        {
            Some(Input::Key(self.epoch.read(cx).committed_value()?.to_owned(),
                self.key.read(cx).committed_value()?.to_owned()))
        }
        else
        {
            Some(Input::Identity(self.query.read(cx).committed_value()?.to_owned()))
        }
    }

    /// @brief 잘못된 값이거나 명령을 바꿨다면 앞선 성공과 실패를 모두 지운다.
    fn invalidate(&mut self)
    {
        self.submitted = None;
        self.result = None;
        self.pending = None;
    }

    /// @brief 편집기와 주요 조작은 고정하고 긴 검증 표만 독립적으로 스크롤한다.
    pub(crate) fn render(&self, working: bool, compact: bool, cx: &mut Context<Studio>) -> gpui::Stateful<Div>
    {
        let mode = if self.by_key { "ID로 확인" } else { "원래 요청 키로 확인" };
        let visibility = if self.key_hidden { "요청 키 보기" } else { "요청 키 가리기" };
        let location = crate::recent_projects::display_path(self.project.source.path());
        let short = crate::recent_projects::abbreviated_path(self.project.source.path());
        let project = label("edit-authority-path", format!("조회 위치  {short}"))
            .aria_label(format!("조회 위치 {location}")).aria_value(location.clone());
        let (heading, escape, back, policy) = if working
        {
            ("요청 영수증 조회", "Esc · 원래 작업으로 돌아가기", "작업으로 돌아가기",
                "읽기 전용 · 같은 요청을 다시 보내지 않습니다. 진행 중인 작업은 계속되며 조회 시점의 기록을 표시합니다.")
        }
        else
        {
            ("변경 결과 확인", "Esc · 복구 후보로 돌아가기", "저장본과 복구 후보로 돌아가기",
                "읽기 전용 · 같은 요청을 다시 보내지 않습니다. 조회 중인 입력은 이 창에서 유지됩니다.")
        };
        let controls = self.controls;
        let mode = controls.bind(control("edit-authority-mode", mode, 6), cx, Studio::switch_authority_input);
        // 표 머리와 첫 자료 행을 함께 읽을 수 있도록 낮은 창에서는 바깥 여백부터 줄인다.
        let panel = div().id(controls.id()).w_full().max_w(gpui::rems(58.)).max_h(gpui::relative(1.)).min_h_0()
            .flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c)).p_4()
            .when(compact, |panel| panel.p_2().gap_1())
            .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd5deea))
            .on_key_down(cx.listener(move |studio, event, window, cx|
            {
                if controls.active(studio, window)
                {
                    studio.authority_key(event, window, cx);
                }
            }))
            .child(div().flex_none().flex().flex_wrap().gap_2().items_center().p_2().bg(rgb(0xf4f7fb))
                .when(compact, |bar| bar.py_1())
                .child(section_title(heading).flex_grow(1.))
                .when(self.by_key, |bar|
                {
                    let toggle = control("edit-authority-key-visibility", visibility, 5);
                    bar.child(controls.bind(toggle, cx, Studio::toggle_request_visibility))
                })
                .child(mode))
            .child(self.project.heading())
            .child(crate::tool_icons::hint(project, "조회할 프로젝트 위치", &location, None))
            .child(label("edit-authority-policy", policy.to_owned())
                .p_2().when(compact, |notice| notice.py_1().text_xs()).bg(rgb(0xfff6e6)).text_color(rgb(0x77400b)))
            .when(!self.by_key, |panel| panel.child(self.query.clone()))
            .when(self.by_key && !self.key_hidden, |panel| panel.child(self.epoch.clone()).child(self.key.clone()))
            .when(self.by_key && self.key_hidden, |panel| panel.child(label("edit-authority-key-hidden",
                "발급 구간과 요청 키를 가렸습니다. 다시 확인할 때 같은 입력을 사용합니다.".to_owned())));
        let content = match &self.result
        {
            _ if self.pending.is_some() => panel.child(self.message("프로젝트 기록 확인 중", false, compact)),
            Some(Ok(data)) => panel.child(self.message(report::summary(data), false, compact)).child(report::rows(data, &self.scroll)),
            Some(Err(error)) => panel.child(self.message(error, true, compact)),
            None => panel.child(label("edit-authority-help", if self.by_key
            {
                "발급 구간과 키의 공백을 유지하세요. 취소·판정·파일 조각은 각각 보낸 키로, 후보 채택은 새 사본에서 확인하세요."
            }
            else
            {
                "명령, 작업, 발행, 첨부, 연구, PCB 전송 또는 RF 캠페인 ID를 입력하세요. 개별 응답은 원래 요청 키로 확인합니다."
            }.to_owned())),
        };
        let hint = if matches!(self.result, Some(Ok(_)))
        {
            if compact
            {
                "Esc 복귀 · 상태에서 Home/End로 표 이동".to_owned()
            }
            else
            {
                format!("{escape} · 상태에 초점을 두고 Home, End로 표 이동")
            }
        }
        else
        {
            escape.to_owned()
        };
        let back = control("edit-authority-back", back, 11);
        let read = crate::workspace::control_frame_base(controls.read_id(), "상태 다시 확인", 9)
            .accessibility_id("edit-authority-read")
            .child("상태 다시 확인").track_focus(&self.read)
            .bg(rgb(0x1464ce)).text_color(rgb(0xffffff))
            .hover(|style| style.bg(rgb(0x1157b3))).focus(|style| style.bg(rgb(0x10488f)));
        content.child(div().flex_none().flex().flex_wrap().items_center().gap_2()
            .when(!compact, |footer| footer.pt_2())
            .child(label("edit-authority-escape", hint).when(compact, |hint| hint.text_xs()).flex_1().min_w(gpui::px(110.)))
            .child(controls.bind(back, cx, Studio::close_edit_authority))
            .child(controls.bind(read, cx, Studio::lookup_edit_authority)))
    }

    /// @brief 성공·미확인·실패를 접근성 상태로 제공하고 입력 위치를 잃지 않도록 한다.
    fn message(&self, text: &str, failed: bool, compact: bool) -> gpui::Stateful<Div>
    {
        div().id("edit-authority-status").accessibility_id("edit-authority-status").track_focus(&self.status)
            .role(if failed { Role::Alert } else { Role::Status }).aria_label(text.to_owned())
            .bg(rgb(if failed { 0xffeeee } else { 0xeaf3ff })).p_2().when(compact, |status| status.py_1())
            .border_1().border_color(rgb(0xd5deea)).focus(|item| item.border_color(rgb(0x1464ce)))
            .child(text.to_owned())
    }
}

impl Studio
{
    /// @brief 조합 중에는 한글 확정과 취소를 입력기에서 처리한다.
    fn authority_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &self.authority else
        {
            return;
        };
        let key = event.keystroke.key.as_str();
        if view.input(cx).is_none() || (matches!(key, "escape" | "enter")
            && (event.is_held || event.keystroke.modifiers.modified()))
        {
            return;
        }
        match key
        {
            "escape" => self.close_edit_authority(window, cx),
            "enter" if view.by_key && !view.key_hidden && view.epoch.read(cx).focus.is_focused(window) =>
            {
                view.key.read(cx).focus.clone().focus(window, cx);
            }
            "enter" if (!view.by_key && view.query.read(cx).focus.is_focused(window))
                || (view.by_key && !view.key_hidden && view.key.read(cx).focus.is_focused(window)) =>
            {
                self.lookup_edit_authority(window, cx);
            }
            key if view.status.is_focused(window) && matches!(view.result, Some(Ok(_)))
                && super::layout::scroll_report(&view.scroll, key) =>
            {
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
