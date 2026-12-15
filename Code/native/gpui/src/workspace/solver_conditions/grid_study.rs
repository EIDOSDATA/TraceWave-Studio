//! @brief 저장 해석 조건으로 격자 연구 초안을 편집하고 검토한 계획을 해당 개정에 고정한다.

use super::{Pane, Workspace, control, label, rows, section_title, shown, table_with_spans, termination::output_number, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, SharedString, Subscription,
    Window, div, prelude::*};
use serde_json::{Number, Value, json};
use tracewave_core::{DesktopStudyPlan, Error, Result};
use uuid::Uuid;

mod criteria;
mod departure;
mod feedback;
mod layout;
mod levels;
mod navigation;
mod recording;
mod setup;
use criteria::StudyCriteria;
use feedback::Feedback;
use navigation::StudyNavigation;
use recording::StudyRecording;

const FIELD_NAMES: [(&str, &str, &str); 10] = [
    ("name", "연구 이름", "name"),
    ("start", "시작 주파수 (GHz)", "settings.frequency_hz.start"),
    ("stop", "끝 주파수 (GHz)", "settings.frequency_hz.stop"),
    ("count", "표본 수", "settings.frequency_hz.count"),
    ("air", "공기 여백 (mm)", "settings.air_padding_mm"),
    ("steps", "최대 계산 단계", "settings.max_timesteps"),
    ("termination", "종료 에너지 비율", "settings.end_criterion"),
    ("time", "후보별 시간 한도 (초)", "case_timeout_seconds"),
    ("air-cell", "공기 최대 셀 (mm)", "settings.mesh_policy.air_cell_mm"),
    ("air-growth", "공기 격자 성장률", "settings.mesh_policy.growth_ratio"),
];

#[derive(Clone, Copy, PartialEq)]
enum StudyPage
{
    Setup,
    Recording,
    Criteria,
}

struct Field
{
    input: Entity<Note>,
    initial: String,
    anchor: ScrollAnchor,
    _reveal: Subscription,
    _edit: Subscription,
}

impl Field
{
    fn new(id: String, title: SharedString, value: String, index: isize, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let input = cx.new(|cx| Note::new(id, title, cx).with_value(value.clone()).with_tab_index(index));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let focus = input.read(cx).focus.clone();
        let reveal = scroll_focus(&focus, &anchor, window, cx);
        let edit = cx.observe(&input, |_, _, cx| cx.notify());
        Self { input, initial: value, anchor, _reveal: reveal, _edit: edit }
    }

    fn render(&self) -> Div
    {
        div().w_full().child(div().id(("grid-study-field", self.input.entity_id())).anchor_scroll(Some(self.anchor.clone())).child(self.input.clone()))
    }

    fn entered<'a>(&'a self, cx: &'a Context<Workspace>) -> Result<&'a str>
    {
        self.input.read(cx).committed_value().ok_or(Error::Conflict("입력 중인 문자 조합을 완료하십시오."))
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.input.read(cx).focus.clone().focus(window, cx);
    }
}

#[derive(PartialEq)]
struct StudyValues
{
    specification: Value,
    timeout: f64,
}

enum PlanStatus
{
    Empty,
    Checking(Uuid),
    Ready { input: StudyValues, plan: Box<DesktopStudyPlan> },
    Saved(Value),
}

pub(in crate::workspace) struct GridStudy
{
    revision: Uuid,
    condition: Uuid,
    name: String,
    template: Value,
    fields: [Field; FIELD_NAMES.len()],
    page: StudyPage,
    navigation: StudyNavigation,
    recording: StudyRecording,
    criteria: StudyCriteria,
    levels: Vec<Field>,
    graded_air: bool,
    plan_focus: FocusHandle,
    plan_anchor: ScrollAnchor,
    actions: [FocusHandle; 3],
    actions_anchor: ScrollAnchor,
    _reveal: Vec<Subscription>,
    status: PlanStatus,
    decision: Option<departure::Decision>,
    error: Option<Feedback>,
    warn_composition: bool,
}

impl GridStudy
{
    fn new(seed: Value, revision: Uuid, condition: Uuid, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let template = seed["specification"].clone();
        let settings = &template["settings"];
        let band = &settings["frequency_hz"];
        let policy = &settings["mesh_policy"];
        let graded_air = policy["kind"] == "graded_air";
        let name = text(&seed["condition_name"]).to_owned();
        let entered = [format!("{name} 격자 연구"), as_ghz(&band["start"]), as_ghz(&band["stop"]), band["count"].to_string(),
            settings["air_padding_mm"].to_string(), settings["max_timesteps"].to_string(), settings["end_criterion"].to_string(),
            seed["case_timeout_seconds"].to_string(), numeric_text(&policy["air_cell_mm"]), numeric_text(&policy["growth_ratio"])];
        let fields = std::array::from_fn(|index| {
            let (id, title, _) = FIELD_NAMES[index];
            let tab = [41, 52, 53, 54, 55, 57, 58, 56, 60, 61][index];
            Field::new(format!("grid-study-{id}"), title.into(), entered[index].clone(), tab, scroll, window, cx)
        });
        let first = Self::level(0, settings["grid_mm"].to_string(), scroll, window, cx);
        let navigation = StudyNavigation::new(window, cx);
        let recording = StudyRecording::new(settings, scroll, window, cx);
        let criteria = StudyCriteria::new(&template, scroll, window, cx);
        let plan_focus = cx.focus_handle().tab_index(62).tab_stop(true);
        let plan_anchor = ScrollAnchor::for_handle(scroll.clone());
        let actions_anchor = ScrollAnchor::for_handle(scroll.clone());
        let mut reveal = vec![scroll_focus(&plan_focus, &plan_anchor, window, cx)];
        let actions = std::array::from_fn(|index| {
            let focus = cx.focus_handle().tab_index(63 + index as isize).tab_stop(true);
            reveal.push(scroll_focus(&focus, &actions_anchor, window, cx));
            focus
        });
        Self { revision, condition, name, template, fields, page:StudyPage::Setup, navigation, recording, criteria, levels:vec![first],
            graded_air, plan_focus, plan_anchor,
            actions, actions_anchor, _reveal:reveal, status:PlanStatus::Empty, decision:None, error:None, warn_composition:false }
    }

    fn level(index: usize, value: String, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Field
    {
        Field::new(format!("grid-study-level-{index}"), format!("수준 {} 기준 격자 (mm)", index + 1).into(),
            value, 42 + index as isize, scroll, window, cx)
    }

    fn direct_frequency(&self) -> bool
    {
        self.template["settings"]["frequency_hz"]["points"].is_array()
    }

    /// @brief 판정 기준의 수준 수와 계획 확인에서 같은 값과 감소 순서를 검사한다.
    fn level_values(&self, cx: &Context<Workspace>) -> Result<Vec<Value>>
    {
        let mut levels = Vec::with_capacity(self.levels.len());
        for (index, field) in self.levels.iter().enumerate()
        {
            levels.push(levels::level(field.entered(cx)?, index, levels.last())?);
        }
        Ok(levels)
    }

    /// @brief 유효한 격자 수준과 편집 중인 해석 조건을 연구 계획의 입력으로 모은다.
    fn values(&self, cx: &Context<Workspace>) -> Result<StudyValues>
    {
        let mut specification = self.template.clone();
        specification["name"] = json!(self.fields[0].entered(cx)?.trim());
        let levels = self.level_values(cx)?;
        specification["settings"]["grid_mm"] = levels.last().cloned().ok_or(Error::Schema("격자 수준이 필요합니다."))?;
        specification["grid_levels_mm"] = json!(levels);
        if !self.direct_frequency()
        {
            specification["settings"]["frequency_hz"] = json!({"start":ghz_to_hz(self.number(1, cx)?, FIELD_NAMES[1].2)?,
                "stop":ghz_to_hz(self.number(2, cx)?, FIELD_NAMES[2].2)?,"count":self.integer(3, cx)?});
        }
        specification["settings"]["air_padding_mm"] = self.number(4, cx)?;
        specification["settings"]["max_timesteps"] = json!(self.integer(5, cx)?);
        specification["settings"]["end_criterion"] = self.number(6, cx)?;
        if self.graded_air
        {
            specification["settings"]["mesh_policy"] = json!({"kind":"graded_air",
                "air_cell_mm":self.number(8, cx)?,"growth_ratio":self.number(9, cx)?});
        }
        else if let Some(settings) = specification["settings"].as_object_mut()
        {
            settings.remove("mesh_policy");
        }
        self.recording.apply_to(&mut specification["settings"], cx)?;
        self.criteria.apply_to(&mut specification, cx)?;
        let timeout = self.number(7, cx)?.as_f64().ok_or(Error::Unit("후보별 시간 한도를 초로 입력하십시오."))?;
        Ok(StudyValues { specification, timeout })
    }

    fn number(&self, index: usize, cx: &Context<Workspace>) -> Result<Value>
    {
        output_number(self.fields[index].entered(cx)?, FIELD_NAMES[index].2)
    }

    fn integer(&self, index: usize, cx: &Context<Workspace>) -> Result<u64>
    {
        self.fields[index].entered(cx)?.trim().parse().map_err(|_| Error::FieldContext {
            cause:Box::new(Error::Unit("표본 수와 계산 단계는 정수로 입력하십시오.")), path:FIELD_NAMES[index].2,
        })
    }

    /// @brief 잘못된 입력을 검토할 때만 해당 칸으로 이동하고 이후 교정 중에는 초점을 유지한다.
    fn show_error(&mut self, error: &Error, feedback: Feedback, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = FIELD_NAMES.iter().position(|(_, _, key)| key == path)
            {
                self.page = StudyPage::Setup;
                self.fields[index].focus(window, cx);
            }
            else if let Some(field) = levels::PATHS.iter().position(|key| key == path)
                .and_then(|index| self.levels.get(index))
            {
                self.page = StudyPage::Setup;
                field.focus(window, cx);
            }
            else if self.recording.focus_error(path, window, cx)
            {
                self.page = StudyPage::Recording;
            }
            else if self.criteria.focus_error(path, window, cx)
            {
                self.page = StudyPage::Criteria;
            }
        }
        self.error = Some(feedback);
    }
}

fn field_pair(first: &Field, second: &Field) -> Div
{
    div().flex().gap_2().child(div().flex_1().min_w_0().child(first.render()))
        .child(div().flex_1().min_w_0().child(second.render()))
}

fn ghz_to_hz(value: Value, path: &'static str) -> Result<Value>
{
    value.as_f64().and_then(|value| Number::from_f64(value * 1e9)).map(Value::Number)
        .ok_or_else(|| Error::FieldContext { cause:Box::new(Error::Unit("GHz를 유한한 Hz로 환산할 수 없습니다.")), path })
}

fn numeric_text(value: &Value) -> String
{
    if value.is_number() { value.to_string() } else { String::new() }
}

fn as_ghz(value: &Value) -> String
{
    value.as_f64().map_or_else(String::new, |hz| (hz / 1e9).to_string())
}

fn message(id: &'static str, role: Role, text: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(role).aria_label(text.clone()).child(text)
}

fn plan_table(report: &Value) -> Div
{
    let data = rows(&report["cases"]).iter().enumerate().map(|(index, row)| (format!("grid-study-candidate-{index}"),
        vec![format!("{}", index + 1), shown(&row["grid_mm"], "mm"), shown(&row["grid_points"], "개"),
            shown(&row["cells"], "개"), shown(&row["memory_bytes"], "바이트")])).collect();
    div().flex().flex_col().gap_2().child(message("grid-study-ready", Role::Status,
        "계획 검사 완료 · 같은 외곽과 PML 시작면 확인".to_owned()))
        .child(table_with_spans("grid-study-candidates", "검사한 연구 격자", &["수준", "기준 격자", "격자점", "셀", "예상 메모리"],
            &[1, 2, 2, 2, 3], data))
        .child(label("grid-study-review-budget", format!("후보별 상한 {} · 첫 실행의 해석 상한 합계 {}",
            shown(&report["case_timeout_seconds"], "초"), shown(&report["first_pass_timeout_seconds"], "초"))))
        .when(report["radiation"].is_object(), |pane| pane.child(recording::confirmed_surface(&report["radiation"])))
}

impl Workspace
{
    /// @brief 같은 입력의 미저장 초안만 재사용하고 저장한 연구와 다른 조건의 초안을 구별한다.
    pub(super) fn open_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some((revision, condition)) = self.conditions.as_ref().and_then(|view| view.revision().zip(view.selected)) else
        {
            return;
        };
        let reusable = self.grid_study.as_ref().is_some_and(|study|
        {
            !matches!(study.status, PlanStatus::Saved(_))
                && study.revision == revision && study.condition == condition
        });
        if !reusable
        {
            if self.confirm_study_departure(departure::Action::Replace, window, cx)
            {
                return;
            }
            match self.project.desktop_study_seed(revision, condition)
            {
                Ok(seed) => self.grid_study = Some(Box::new(GridStudy::new(seed, revision, condition, &self.scroll, window, cx))),
                Err(error) =>
                {
                    self.error = Some(error.to_string());
                    cx.notify();
                    return;
                }
            }
        }
        self.return_to_grid_study(window, cx);
    }

    /// @brief 진행 화면에서 돌아오면 현재 탭 또는 저장한 연구의 동작으로 초점을 복원한다.
    pub(in crate::workspace) fn return_to_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.pane = Pane::GridStudy;
        self.scroll.set_offset(Default::default());
        if let Some(study) = &self.grid_study
        {
            study.restore_focus(window, cx);
        }
        cx.notify();
    }

    fn add_study_level(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = self.grid_study.as_mut().filter(|study|
        {
            study.levels.len() < levels::PATHS.len() && !study.composing(cx)
        })
        {
            let field = GridStudy::level(study.levels.len(), String::new(), &self.scroll, window, cx);
            field.focus(window, cx);
            study.levels.push(field);
            cx.notify();
        }
    }

    fn remove_study_level(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = self.grid_study.as_mut().filter(|study| study.levels.len() > 1 && !study.composing(cx))
        {
            study.levels.pop();
            if let Some(level) = study.levels.last()
            {
                level.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn toggle_study_air(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = self.grid_study.as_mut().filter(|study| !study.composing(cx))
        {
            study.graded_air = !study.graded_air;
            if study.graded_air
            {
                study.fields[8].focus(window, cx);
            }
            cx.notify();
        }
    }

    fn close_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.confirm_study_departure(departure::Action::Close, window, cx)
        {
            return;
        }
        self.grid_study = None;
        self.open_solver_review(window, cx);
    }

    fn check_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(study) = self.grid_study.as_mut().filter(|study| !matches!(study.status, PlanStatus::Checking(_))) else
        {
            return;
        };
        let command = Uuid::new_v4();
        let input = match study.values(cx)
        {
            Ok(input) => input,
            Err(error) =>
            {
                study.show_error(&error, Feedback::Input, window, cx);
                cx.notify();
                return;
            }
        };
        let pending = match self.project.begin_desktop_study(study.revision, study.condition, command,
            input.specification.clone(), input.timeout)
        {
            Ok(pending) => pending,
            Err(error) =>
            {
                study.show_error(&error, Feedback::rejection(&error, input), window, cx);
                cx.notify();
                return;
            }
        };
        study.error = None;
        study.status = PlanStatus::Checking(command);
        cx.spawn_in(window, async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move { pending.compute() }).await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    let Some(study) = workspace.grid_study.as_mut()
                        .filter(|study| matches!(study.status, PlanStatus::Checking(id) if id == command)) else
                    {
                        return;
                    };
                    study.status = match result
                    {
                        Ok(plan) => PlanStatus::Ready { input, plan: Box::new(plan) },
                        Err(error) =>
                        {
                            study.error = Some(Feedback::operation(&error));
                            PlanStatus::Empty
                        }
                    };
                    if workspace.pane == Pane::GridStudy && study.decision.is_none()
                    {
                        study.reveal_checked_action(window, cx);
                    }
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }

    fn publish_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(study) = &mut self.grid_study else
        {
            return;
        };
        let valid = match &study.status
        {
            PlanStatus::Ready { input, .. } => study.values(cx).as_ref().is_ok_and(|current| current == input),
            _ => false,
        };
        if valid
        {
            if let PlanStatus::Ready { plan, .. } = std::mem::replace(&mut study.status, PlanStatus::Empty)
            {
                match self.project.publish_desktop_study(*plan)
                {
                    Ok(response) =>
                    {
                        study.status = PlanStatus::Saved(response);
                        study.error = None;
                        study.restore_focus(window, cx);
                    }
                    Err(error) => study.show_error(&error, Feedback::operation(&error), window, cx),
                }
            }
        }
        cx.notify();
    }
}
