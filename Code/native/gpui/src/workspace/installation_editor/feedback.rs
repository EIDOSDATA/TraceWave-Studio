//! @brief 설치 조건에서 오류가 난 칸만 다시 검사하고 초점과 진단을 함께 표시한다.

use super::draft::caption;
use super::model::KEYS;
use super::validation::checked_value;
use super::{InstallationEditor, Workspace};
use crate::workspace::input_review::input_detail;
use gpui::{App, Context, Div, Role, Stateful, Window, div, prelude::*, rgb};
use tracewave_core::Error;

/// @brief 원본 진단과 입력 위치는 표시 언어를 바꾸어도 같은 항목을 가리킨다.
pub(super) struct Issue
{
    pub key: &'static str,
    pub original: String,
    pub guidance: String,
}

/// @brief 사용자가 읽을 해결 문구와 원래 진단을 구분한다.
pub(super) fn alert(message: &str, guidance: &str) -> Stateful<Div>
{
    let banner = div().id("installation-error").accessibility_id("installation-error")
        .role(Role::Alert).aria_label(message.to_owned())
        .border_l_2().border_color(rgb(0x942b1b)).px_2().py_1().bg(rgb(0xffeeee))
        .text_color(rgb(0x942b1b)).child(guidance.to_owned());
    crate::tool_icons::hint(banner, "설치 조건 진단", message, None)
}

impl InstallationEditor
{
    /// @brief 코어의 입력 검사에서 식별한 칸에만 초점을 보낸다. 일반 오류와 조합 중인 원문은 유지한다.
    pub(super) fn report_input_error(&mut self, error: Error, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Error::FieldContext { path, .. } = &error
            && self.draft.committed(path, cx).is_some()
        {
            self.error = None;
            self.recheck = Some(*path);
            self.draft.correct(path, window, cx);
            return;
        }
        self.recheck = None;
        self.error = Some(crate::core_display::error(&error));
    }

    /// @brief 변경한 수치가 유효해지는 즉시 이전 경고를 거둔다. 적용은 전체 검토를 거쳐야 한다.
    pub(super) fn issue(&self, cx: &App) -> Option<Issue>
    {
        let key = self.recheck?;
        let entered = self.draft.committed(key, cx)?;
        let error = checked_value(&self.source, key, entered).err()?;
        let title = caption(&self.source.report, key);
        let message = crate::core_display::error(&error);
        let guidance = match (key, error)
        {
            ("name", Error::Schema(_)) => "이름을 1자 이상 128자 이내로 입력하십시오.",
            ("reason", Error::Schema(_)) => "변경 사유를 1자 이상 512자 이내로 입력하십시오.",
            (_, Error::Schema(_)) => "공백만 입력할 수 없습니다. 512자 이내로 쓰거나 미정이면 비우십시오.",
            _ => input_detail(&message),
        };
        Some(Issue
        {
            key,
            original: format!("{message} · {title}"),
            guidance: guidance.replace("degC", "°C"),
        })
    }

    /// @brief 적용 전 편집으로 돌아가면 양식 순서에서 첫 변경 항목으로 이동한다.
    pub(super) fn edit_review(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.applied.is_some() || self.departure.is_some()
        {
            return;
        }
        let Some(review) = self.review.take() else
        {
            return;
        };
        let key = KEYS.into_iter().find(|key| review.fields.values[key] != self.source.fields.values[key])
            .unwrap_or("name");
        self.error = None;
        self.draft.focus(key, window, cx);
        cx.notify();
    }
}
