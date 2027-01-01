//! @brief 격자 연구의 포트, 방사 및 독립 손실 기준과 출처를 고정한다.

use super::{Field, Pane, PlanStatus, StudyPage, Workspace, control, feedback::{Issue, Target}, label, navigation::command, numeric_text};
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, Context, Div, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod bounds;
mod correction;
mod minimum;
mod overview;

pub(super) use correction::guidance;

struct Entry
{
    key: &'static str,
    title: &'static str,
    path: &'static str,
}

const PORT: [Entry; 3] = [
    Entry { key:"minimum_levels", title:"포트 판정 최소 수준", path:"port_profile.minimum_levels" },
    Entry { key:"max_s11_complex_delta", title:"복소 S11 차이 한도", path:"port_profile.max_s11_complex_delta" },
    Entry { key:"max_resonance_relative_shift", title:"공진의 상대 이동 한도", path:"port_profile.max_resonance_relative_shift" },
];
const RADIATION: [Entry; 10] = [
    Entry { key:"minimum_levels", title:"방사 판정 최소 수준", path:"radiation_profile.minimum_levels" },
    Entry { key:"max_pattern_delta", title:"정규 방사 패턴 차이 한도", path:"radiation_profile.max_pattern_delta" },
    Entry { key:"max_radiated_relative_delta", title:"방사 전력 상대 변화 한도", path:"radiation_profile.max_radiated_relative_delta" },
    Entry { key:"max_directivity_delta_db", title:"지향성 차이 한도 (dB)", path:"radiation_profile.max_directivity_delta_db" },
    Entry { key:"max_gain_delta_db", title:"이득 차이 한도 (dB)", path:"radiation_profile.max_gain_delta_db" },
    Entry { key:"max_efficiency_delta", title:"효율 차이 한도", path:"radiation_profile.max_efficiency_delta" },
    Entry { key:"max_s11_complex_delta", title:"방사 비교의 복소 S11 차이 한도", path:"radiation_profile.max_s11_complex_delta" },
    Entry { key:"max_sphere_relative_error", title:"구면 적분 상대 오차 한도", path:"radiation_profile.max_sphere_relative_error" },
    Entry { key:"max_passivity_excess", title:"수동성 초과 허용값", path:"radiation_profile.max_passivity_excess" },
    Entry { key:"max_port_balance_relative_error", title:"포트 수지 상대 잔차 한도", path:"radiation_profile.max_port_balance_relative_error" },
];
const LOSS: [Entry; 3] = [
    Entry { key:"minimum_levels", title:"독립 손실 판정 최소 수준", path:"loss_profile.minimum_levels" },
    Entry { key:"max_relative_delta", title:"인접 독립 손실의 상대 변화 한도", path:"loss_profile.max_relative_delta" },
    Entry { key:"absolute_fraction_floor", title:"작은 손실의 수용 전력 비율 바닥", path:"loss_profile.absolute_fraction_floor" },
];

struct ProfileFields
{
    entries: &'static [Entry],
    fields: Vec<Field>,
    button: FocusTarget,
    prior: Value,
    edited_id: Uuid,
}

impl ProfileFields
{
    /// @brief 원래 수치와 식별자를 탭 전환 및 기준 묶음 전환 후에도 유지한다.
    fn new(entries: &'static [Entry], source: &Value, order: isize, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let fields = entries.iter().enumerate().map(|(index, entry)|
        {
            Field::new(format!("grid-study-criteria-{}", entry.path.replace('.', "-")), entry.title.into(),
                numeric_text(&source[entry.key]), 46 + index as isize, scroll, window, cx)
        }).collect();
        let button = FocusTarget::new(order, window, cx);
        Self { entries, fields, button, prior: source.clone(), edited_id: Uuid::new_v4() }
    }

    /// @brief 좁은 창에서는 긴 한글 기준명과 입력란을 다음 행에 배치한다.
    fn render(&self, issue: Option<&Issue>) -> Div
    {
        div().flex().flex_wrap().gap_2().children(self.fields.iter().enumerate().map(|(index, field)|
        {
            let warning = issue.filter(|problem| matches!(problem.target, Target::Criterion { field, .. } if field == index));
            // @brief 첫 칸의 스크롤 기준은 바로 위의 수준 안내에 두어 두 항목을 함께 드러낸다.
            let input = if index == 0
            {
                div().w_full().child(field.input.clone())
            }
            else
            {
                field.render()
            };
            div().min_w_0().flex_basis(px(285.)).flex_grow(1.).child(input)
                .when_some(warning, |cell, problem| cell.child(problem.alert()))
        }))
    }

    /// @brief 접힌 묶음을 다시 연 경우 새 배치에서 초점이 남아 있는 입력만 드러낸다.
    fn focus(&self, index: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let field = &self.fields[index];
        let handle = field.input.read(cx).focus.clone();
        let anchor = field.anchor.clone();
        field.focus(window, cx);
        cx.on_next_frame(window, move |_, window, cx|
        {
            if handle.is_focused(window)
            {
                anchor.scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        });
    }

    /// @brief 편집 중인 문자열을 고치지 않고 확정한 수치가 달라진 기준에만 새 식별자를 부여한다.
    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut profile = self.prior.clone();
        for (entry, field) in self.entries.iter().zip(&self.fields)
        {
            profile[entry.key] = entry.parse(field.entered(cx)?)?;
        }
        if profile != self.prior
        {
            profile["id"] = json!(self.edited_id);
        }
        Ok(profile)
    }
}

/// @brief 현재 펼친 판정 묶음과 여기에 연결된 입력·단추의 요청을 구분한다.
struct ProfileControls
{
    selected: Option<usize>,
    request: Uuid,
}

impl ProfileControls
{
    fn new() -> Self
    {
        Self { selected: None, request: Uuid::new_v4() }
    }

    /// @brief 현재 묶음만 접을 수 있고 다른 묶음은 펼칠 수 있다.
    fn action(&self, index: usize) -> AccessibleAction
    {
        if self.selected == Some(index) { AccessibleAction::Collapse } else { AccessibleAction::Expand }
    }

    /// @brief 오류 복귀 후 같은 단추가 다시 표시돼도 이전 요청으로 묶음을 전환하지 않는다.
    fn accepts(&self, index: usize, request: Uuid, action: AccessibleAction) -> bool
    {
        self.request == request && self.action(index) == action
    }

    /// @brief 직접 전환과 계획 확인 후 자동 복귀 모두 이전 입력 요청을 만료시킨다.
    fn select(&mut self, selected: Option<usize>)
    {
        if self.selected != selected
        {
            self.selected = selected;
            self.request = Uuid::new_v4();
        }
    }
}

pub(super) struct StudyCriteria
{
    profiles: [ProfileFields; 3],
    controls: ProfileControls,
}

impl StudyCriteria
{
    /// @brief 표와 편집기는 같은 포트, 방사, 독립 손실 입력을 참조한다.
    pub(super) fn new(specification: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let profiles = [
            ProfileFields::new(&PORT, &specification["port_profile"], 42, scroll, window, cx),
            ProfileFields::new(&RADIATION, &specification["radiation_profile"], 43, scroll, window, cx),
            ProfileFields::new(&LOSS, &specification["loss_profile"], 44, scroll, window, cx),
        ];
        Self { profiles, controls: ProfileControls::new() }
    }

    /// @brief 접힌 묶음의 오류는 다른 묶음의 같은 순번에 붙이지 않는다.
    pub(super) fn is_open(&self, profile: usize) -> bool
    {
        self.controls.selected == Some(profile)
    }

    /// @brief 수준 안내는 표와 편집기의 현재 값을 사용하며 접힌 상태에서도 표시한다.
    pub(super) fn render(&self, count: Option<usize>, issue: Option<&Issue>, cx: &mut Context<Workspace>) -> Div
    {
        let request = self.controls.request;
        let selected = self.controls.selected;
        self.overview(cx)
            .child(div().id(format!("grid-study-criteria-buttons-{request}")).flex().flex_wrap().gap_2().children([
                ("grid-study-port-criteria", "포트 기준 편집"),
                ("grid-study-radiation-criteria", "방사 기준 편집"),
                ("grid-study-loss-criteria", "손실 기준 편집"),
            ].into_iter().enumerate().map(|(index, (id, title))|
            {
                let action = self.controls.action(index);
                let open = action == AccessibleAction::Collapse;
                let button = control(id, title, 42 + index as isize).aria_expanded(open)
                    .when(open, |button| button.bg(rgb(0xdceaf8)).text_color(rgb(0x1157b3)));
                let toggle = move |view: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>|
                {
                    view.open_study_criterion(index, request, action, window, cx);
                };
                let accessible = cx.listener(move |view, _: &(), window, cx| toggle(view, window, cx));
                let button = command(button, cx, toggle)
                    .on_a11y_action(action, move |_, window, cx| accessible(&(), window, cx));
                self.profiles[index].button.track(button)
            })))
            .when_some(selected, |pane, index|
            {
                pane.child(label("grid-study-criteria-fraction-help", overview::help(index).to_owned()))
            })
            .child(self.minimum_notice("grid-study-criteria-minimum", count, cx)
                .when_some(selected, |notice, index|
                {
                    notice.anchor_scroll(Some(self.profiles[index].fields[0].anchor.clone()))
                }))
            .when_some(selected, |pane, index|
            {
                pane.child(self.profiles[index].render(issue).id(format!("grid-study-criteria-fields-{request}")))
            })
    }

    /// @brief 다른 묶음의 오류보다 현재 조합 중인 입력을 먼저 보호한다.
    pub(super) fn apply_to(&self, specification: &mut Value, cx: &Context<Workspace>) -> Result<()>
    {
        if let Some((entry, _)) = self.composition(cx)
        {
            return Err(Error::FieldContext
            {
                cause: Box::new(Error::Conflict("입력 중인 문자 조합을 완료하십시오.")),
                path: entry.path,
            });
        }
        for (name, profile) in ["port_profile", "radiation_profile", "loss_profile"].into_iter().zip(&self.profiles)
        {
            specification[name] = profile.values(cx)?;
        }
        Ok(())
    }

    /// @brief 다른 기준 묶음으로 이동한 뒤에도 변경한 기준값을 찾는다.
    pub(super) fn changed(&self, cx: &Context<Workspace>) -> bool
    {
        self.profiles.iter().flat_map(|profile| &profile.fields).any(|field| field.changed(cx))
    }

    /// @brief 숨겨진 기준의 확정되지 않은 문자도 함께 확인한다.
    fn composition(&self, cx: &Context<Workspace>) -> Option<(&Entry, &Field)>
    {
        self.profiles.iter().flat_map(|profile| profile.entries.iter().zip(&profile.fields))
            .find(|(_, field)| field.entered(cx).is_err())
    }

    /// @brief 상위 연구 탭과 닫기 명령이 동일한 조합 상태를 검사한다.
    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.composition(cx).is_some()
    }

    /// @brief 서로 다른 묶음에 같은 키가 있어도 오류의 전체 경로로 원래 필드를 찾는다.
    pub(super) fn focus_error(&mut self, path: &str, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let Some((profile, field, _)) = correction::locate(path) else
        {
            return false;
        };
        self.controls.select(Some(profile));
        self.profiles[profile].focus(field, window, cx);
        true
    }
}

impl Workspace
{
    /// @brief 조합 중에는 같은 묶음 닫기와 다른 묶음 열기를 모두 보류한다.
    fn open_study_criterion(&mut self, index: usize, request: Uuid, action: AccessibleAction,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(study) = &mut self.grid_study else
        {
            return;
        };
        if self.pane != Pane::GridStudy || study.page != StudyPage::Criteria || study.decision.is_some()
            || matches!(study.status, PlanStatus::Saved(_)) || !study.criteria.controls.accepts(index, request, action)
        {
            return;
        }
        let criteria = &mut study.criteria;
        if let Some((_, field)) = criteria.composition(cx)
        {
            field.focus(window, cx);
            return;
        }
        if action == AccessibleAction::Collapse
        {
            criteria.controls.select(None);
            criteria.profiles[index].button.focus(window, cx);
        }
        else
        {
            criteria.controls.select(Some(index));
            criteria.profiles[index].focus(0, window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::{AccessibleAction::{Collapse, Expand}, ProfileControls, correction};

    /// @brief 포트 열기와 닫기, 방사에서 손실과 포트로 전환할 때 단추별 접근성 동작을 검증한다.
    #[test]
    fn profile_actions_follow_expansion_and_reject_previous_requests()
    {
        let mut controls = ProfileControls::new();
        for (index, action, next) in [
            (0, Expand, Some(0)), (0, Collapse, None), (1, Expand, Some(1)),
            (2, Expand, Some(2)), (0, Expand, Some(0)),
        ]
        {
            let request = controls.request;
            assert_eq!(controls.action(index), action);
            assert!(controls.accepts(index, request, action));
            assert!(!controls.accepts(index, request, if action == Expand { Collapse } else { Expand }));
            controls.select(next);
            assert!(!controls.accepts(index, request, action));
            for profile in 0..3
            {
                assert_eq!(controls.action(profile), if next == Some(profile) { Collapse } else { Expand });
            }
        }
    }

    /// @brief 같은 복소 S11 항목의 오류가 원래 묶음을 열어도 접기 전 요청은 되살아나지 않는다.
    #[test]
    fn correction_expires_hidden_profile_controls()
    {
        let mut controls = ProfileControls::new();
        controls.select(Some(1));
        let radiation = controls.request;
        controls.select(Some(0));
        let port = controls.request;
        let (profile, field, _) = correction::locate("radiation_profile.max_s11_complex_delta").unwrap();
        assert_eq!((profile, field), (1, 6));
        controls.select(Some(profile));
        let corrected = controls.request;
        assert_ne!(corrected, radiation);
        assert_ne!(corrected, port);
        assert!(!controls.accepts(profile, radiation, Collapse));
        assert!(!controls.accepts(0, port, Expand));
        assert!(controls.accepts(0, corrected, Expand));
        controls.select(Some(profile));
        assert_eq!(controls.request, corrected);
        controls.select(None);
        controls.select(Some(profile));
        assert_ne!(controls.request, corrected);
    }
}
