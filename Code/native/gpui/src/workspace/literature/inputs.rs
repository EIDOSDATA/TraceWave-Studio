//! @brief 입력만 확인한 계산은 후보 검토와 분리하고 카드별 직접 입력을 그대로 보존한다.

use super::{Draft, Field, LiteratureView, Value, Workspace, rows, string};
use gpui::{App, Context, Window};

mod correction;
use correction::Correction;
mod form;
mod layout;
mod source;
#[cfg(test)]
mod tests;

/// @brief 한 번에 한 카드의 생성 방식만 표시한다. 명시 치수와 모든 초기식, 목표 계산 전환에 쓸 초점을 준비한다.
pub(super) fn method_count(cards: &[Value]) -> usize
{
    cards.iter().map(|card| rows(&card["seed_recipes"]).len() + 1).max().unwrap_or(0).max(2)
}

/// @brief 목표 기반 치수 사용은 코어가 지원하는 명시 원호와 명시 평면 IFA에 한정한다.
pub(super) fn target_key(card: &Value) -> Option<&'static str>
{
    match card["template_id"].as_str()
    {
        Some("builtin.explicit_arc") => Some("radius"),
        Some("builtin.explicit_planar_ifa") => Some("radiator_length"),
        _ => None,
    }
}

/// @brief 코어가 돌려준 필드 경로를 현재 카드의 원래 입력 순번과 표시명에 대응시킨다.
fn location<'a>(card: &'a Value, path: &str) -> Option<(usize, &'a str)>
{
    let fields = rows(&card["input_fields"]);
    if let Some(key) = path.strip_prefix("explicit_inputs.").and_then(|path| path.split('.').next())
    {
        let index = fields.iter().position(|field| field["key"] == key)?;
        return Some((index, fields[index]["label"].as_str()?));
    }
    if !rows(&card["seed_recipes"]).is_empty()
    {
        match path
        {
            "seed.frequency" => return Some((fields.len(), "초기식 주파수")),
            "seed.assumption" => return Some((fields.len() + 1, "사용자 가정과 적용 사유")),
            _ => {}
        }
    }
    None
}

/// @brief 사용자 문구의 첫 진단 코드만 분리하고 대상 이름과 해결 방법을 유지한다.
pub(super) fn issue_label(message: &str, code: &str) -> String
{
    if code.is_empty()
    {
        return message.to_owned();
    }
    message.replacen(&format!("{code} · "), "", 1)
}

/// @brief 도체층 선택 누락은 보드 상태에 따라 안내하고 다른 검증 실패는 원래 진단을 유지한다.
pub(super) fn issue_text(card: &Value, issue: &Value, layers_available: bool) -> String
{
    let message = format!("{} · {}", string(&issue["code"]), super::captions::note(string(&issue["message"])));
    let path = issue["details"]["field_path"].as_str().unwrap_or_default();
    let name = match path
    {
        "binding.layer_id" if issue["code"] == "E_SCHEMA" =>
        {
            if layers_available
            {
                return "E_SCHEMA · 배치할 도체층을 선택하십시오.".to_owned();
            }
            return "E_SCHEMA · 기판에 도체층을 먼저 지정하십시오.".to_owned();
        }
        "binding.layer_id" => "도체층",
        "target_refs" => "연결할 목표",
        _ => match location(card, path)
        {
            Some((_, name)) => name,
            None => return message,
        },
    };
    format!("{name} · {message}")
}

impl Draft
{
    /// @brief 입력 방식이나 카드 변경 전에 한글 조합 중인 입력을 분리하지 않는다.
    pub(super) fn composing(&self, cx: &App) -> bool
    {
        self.fields.iter().any(|field| field.note.read(cx).committed_value().is_none())
    }

    /// @brief 계산으로 가린 직접 입력을 덮어쓰지 않으며 표시되는 입력에만 초점을 보낸다.
    pub(super) fn editable(&self, card: &Value, index: usize) -> Option<&Field>
    {
        let field = self.fields.get(index)?;
        let Some(descriptor) = rows(&card["input_fields"]).get(index) else
        {
            return self.recipe.is_some().then_some(field);
        };
        let key = descriptor["key"].as_str()?;
        if field.from_card || (self.recipe.is_some() && key == "length")
            || (self.target_size && target_key(card) == Some(key))
        {
            return None;
        }
        Some(field)
    }
}

impl LiteratureView
{
    /// @brief 입력 및 검토 화면에서 오류를 수정할 때 기존 표시 필드로 복귀한다.
    pub(in crate::workspace::literature) fn focus_input(
        &self, review: Option<&Value>, window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let path = review.and_then(|report| report["issues"][0]["details"]["field_path"].as_str());
        if path == Some("binding.layer_id")
            && let Some(choice) = draft.binding.and_then(|index| self.layer_choices.get(index))
                .or_else(|| self.layer_choices.first())
        {
            choice.focus_after_layout(&self.scroll, window, cx);
            return;
        }
        let correction = review.and_then(|report| self.input_correction(report));
        if let Some(Correction::Target(index)) = correction
            && let Some(choice) = self.target_choices.get(index + 1)
        {
            if index == 0
            {
                // @brief 첫 목표와 함께 필수 표시와 현재 도체층을 드러내고 좁은 창에서는 목표를 우선한다.
                self.scroll.set_offset(Default::default());
            }
            choice.focus_after_layout(&self.scroll, window, cx);
            return;
        }
        let field_path = if correction == Some(Correction::Sweep)
        {
            Some("explicit_inputs.sweep_angle")
        }
        else
        {
            path
        };
        let specific = field_path.and_then(|path| location(card, path))
            .and_then(|(index, _)| draft.editable(card, index));
        let Some(field) = specific.or_else(|| (0..draft.fields.len()).find_map(|index| draft.editable(card, index)))
        else
        {
            self.review_focus.focus(window, cx);
            return;
        };
        let anchor = field.anchor.clone();
        let focus = field.note.read(cx).focus.clone();
        focus.focus(window, cx);
        cx.on_next_frame(window, move |_, window, cx|
        {
            if focus.is_focused(window)
            {
                anchor.scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        });
    }

    /// @brief 초기식이나 결과로 가려질 입력의 한글 조합을 확인한다.
    pub(in crate::workspace::literature) fn allow_input_change(&mut self, cx: &App) -> bool
    {
        if self.drafts[self.selected].composing(cx)
        {
            self.error = Some("한글 입력을 확정한 뒤 전환하십시오.".to_owned());
            return false;
        }
        true
    }
}

impl Workspace
{
    /// @brief 형상 미리보기나 나중에 쓸 수 있는 적용 해시 없이 명시 입력의 산술만 확인한다.
    fn check_literature_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else
        {
            return;
        };
        if !view.editing || view.preview.is_some() || view.closing.is_some()
        {
            return;
        }
        view.checked = None;
        view.error = None;
        if !view.allow_input_change(cx)
        {
            cx.notify();
            return;
        }
        let Some(input) = view.request(cx) else
        {
            view.error = Some("현재 선택한 목표 개정과 입력 방식을 다시 확인하십시오.".to_owned());
            cx.notify();
            return;
        };
        match self.project.check_desktop_template_inputs(&input)
        {
            Ok(report) =>
            {
                view.notes_scroll.set_offset(Default::default());
                if !rows(&report["issues"]).is_empty()
                {
                    view.focus_input(Some(&report), window, cx);
                }
                view.checked = Some((input, report));
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }
}
