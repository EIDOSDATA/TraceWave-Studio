//! @brief 저장 해석 조건으로 격자 연구 초안을 편집하고 검토한 계획을 해당 개정에 고정한다.

use super::{Pane, Workspace, control, label, rows, section_title, shown, table_with_spans, termination::output_number, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, SharedString, Subscription,
    Window, div, prelude::*, rgb};
use serde_json::{Number, Value, json};
use tracewave_core::{DesktopStudyPlan, Error, Result};
use uuid::Uuid;

mod criteria;
mod recording;
use criteria::StudyCriteria;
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
    anchor: ScrollAnchor,
    _reveal: Subscription,
    _edit: Subscription,
}

impl Field
{
    fn new(id: String, title: SharedString, value: String, index: isize, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let input = cx.new(|cx| Note::new(id, title, cx).with_value(value).with_tab_index(index));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let focus = input.read(cx).focus.clone();
        let reveal = scroll_focus(&focus, &anchor, window, cx);
        let edit = cx.observe(&input, |_, _, cx| cx.notify());
        Self { input, anchor, _reveal: reveal, _edit: edit }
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
    error: Option<String>,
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
        Self { revision, condition, name, template, fields, page:StudyPage::Setup, recording, criteria, levels:vec![first],
            graded_air, plan_focus, plan_anchor,
            actions, actions_anchor, _reveal:reveal, status:PlanStatus::Empty, error:None }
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

    fn values(&self, cx: &Context<Workspace>) -> Result<StudyValues>
    {
        let mut specification = self.template.clone();
        specification["name"] = json!(self.fields[0].entered(cx)?.trim());
        let mut levels = Vec::with_capacity(self.levels.len());
        for field in &self.levels
        {
            levels.push(output_number(field.entered(cx)?, "grid_levels_mm")?);
        }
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

    pub(in crate::workspace) fn render(&self, current: Option<Uuid>, cx: &mut Context<Workspace>) -> Div
    {
        let applied = matches!(self.status, PlanStatus::Saved(_));
        let active = current == Some(self.revision) && !applied;
        let working = matches!(self.status, PlanStatus::Checking(_));
        let ready = match &self.status
        {
            PlanStatus::Ready { input, plan } if active && self.values(cx).as_ref().is_ok_and(|draft| draft == input) => Some(plan.report()),
            _ => None,
        };
        let mut pane = div().flex().flex_col().gap_3().p_3().border_1().border_color(rgb(0xd0d8e3))
            .child(div().id("grid-study-header").anchor_scroll(Some(self.fields[0].anchor.clone())).flex().flex_col().gap_2()
                .child(section_title("프로젝트 연구 / 격자 수렴"))
                .child(label("grid-study-origin", format!("저장 조건 {} · 입력 개정 {}", self.name, self.revision))));
        if applied
        {
            if let PlanStatus::Saved(receipt) = &self.status
            {
                pane = pane.child(message("grid-study-saved", Role::Status, format!(
                    "연구 저장 완료 · 연구 {} · 스냅샷 {}", text(&receipt["study_id"]), text(&receipt["snapshot"]["snapshot_id"]))))
                    .when_some(uuid(&receipt["study_id"]), |pane, id| pane.child(div().flex()
                        .child(control("grid-study-open-progress", "저장한 연구 진행 열기", 62)
                            .on_click(cx.listener(move |view, _, window, cx| view.open_study_progress(Some(id), window, cx))))));
            }
        }
        else
        {
            pane = pane.child(self.tabs(cx))
                .when(self.page == StudyPage::Recording, |pane| pane.child(self.recording.render(cx)))
                .when(self.page == StudyPage::Criteria, |pane| pane.child(self.criteria.render(cx)))
                .when(self.page == StudyPage::Setup, |pane| pane.child(div().flex().gap_3()
                .child(div().min_w_0().flex_1().flex().flex_col().gap_2().child(self.fields[0].input.clone())
                    .child(section_title("격자 수준 / 거친 격자부터"))
                    .children(self.levels.iter().map(Field::render))
                    .child(div().flex().flex_wrap().gap_2()
                        .when(self.levels.len() < 6, |row| row.child(control("grid-study-level-add", "수준 추가", 48)
                            .on_click(cx.listener(|view, _, window, cx| view.add_study_level(window, cx)))))
                        .when(self.levels.len() > 1, |row| row.child(control("grid-study-level-remove", "마지막 수준 삭제", 49)
                            .on_click(cx.listener(|view, _, window, cx| view.remove_study_level(window, cx)))))))
                .child(div().min_w_0().flex_1().flex().flex_col().gap_2()
                    .when(self.direct_frequency(), |column| column.child(label("grid-study-direct",
                        format!("저장한 직접 주파수 표본 {}점", rows(&self.template["settings"]["frequency_hz"]["points"]).len()))))
                    .when(!self.direct_frequency(), |column| column
                        .child(field_pair(&self.fields[1], &self.fields[2]))
                        .child(self.fields[3].render()))
                    .child(field_pair(&self.fields[4], &self.fields[7]))
                    .child(field_pair(&self.fields[5], &self.fields[6]))
                    .child(div().flex().child(control("grid-study-air-policy",
                        if self.graded_air { "균일 공기 격자로 전환" } else { "성장 공기 격자 사용" }, 59)
                        .on_click(cx.listener(|view, _, window, cx| view.toggle_study_air(window, cx)))))
                    .when(self.graded_air, |column| {
                        column.child(field_pair(&self.fields[8], &self.fields[9]))
                    }))))
                .when(!active, |pane| pane.child(message("grid-study-stale", Role::Alert,
                    "현재 저장 개정이 바뀌었습니다. 연구 초안을 다시 여십시오.".to_owned())))
                .when(working, |pane| pane.child(message("grid-study-working", Role::Status, "격자 수준의 실행 입력을 검사 중입니다.".to_owned())))
                .when(matches!(self.status, PlanStatus::Ready { .. }) && ready.is_none() && active, |pane| pane.child(message(
                    "grid-study-recheck", Role::Status, "변경한 입력으로 계획을 다시 확인하십시오.".to_owned())))
                .when_some(ready, |pane, report| pane.child(div().id("grid-study-plan-review").accessibility_id("grid-study-plan-review")
                    .role(Role::Group).aria_label("격자 연구 계획 검토").track_focus(&self.plan_focus)
                    .anchor_scroll(Some(self.plan_anchor.clone())).child(plan_table(report))));
        }
        pane.when_some(self.error.clone(), |pane, detail| pane.child(message("grid-study-error", Role::Alert, detail)))
            .child(div().id("grid-study-actions").anchor_scroll(Some(self.actions_anchor.clone())).flex().flex_wrap().gap_2()
                .child(control("grid-study-close", "닫기", 63).track_focus(&self.actions[0])
                    .on_click(cx.listener(|view, _, window, cx| view.close_grid_study(window, cx))))
                .when(active, |row| row.child(control("grid-study-check", "계획 확인", 64).track_focus(&self.actions[1])
                    .on_click(cx.listener(|view, _, window, cx| view.check_grid_study(window, cx)))))
                .when(ready.is_some(), |row| row.child(control("grid-study-save", "새 연구 저장", 65).track_focus(&self.actions[2])
                    .on_click(cx.listener(|view, _, window, cx| view.publish_grid_study(window, cx))))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.grid_study.as_ref().is_some_and(|study| {
                    study.fields.iter().chain(&study.levels).all(|field| field.entered(cx).is_ok())
                        && !study.recording.composing(cx) && !study.criteria.composing(cx)
                })
                {
                    view.close_grid_study(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn tabs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let tabs = [("grid-study-tab-setup", "격자 / 해석 조건", StudyPage::Setup),
            ("grid-study-tab-recording", "방사 / 독립 손실", StudyPage::Recording),
            ("grid-study-tab-criteria", "초기 판정 기준", StudyPage::Criteria)];
        div().child(div().id("grid-study-tabs").accessibility_id("grid-study-tabs").role(Role::TabList)
            .aria_label("프로젝트 연구 탭").flex().gap_2().children(tabs.into_iter().enumerate().map(|(index, (id, title, page))| {
                let selected = self.page == page;
                control(id, title, 38 + index as isize).role(Role::Tab).aria_selected(selected)
                    .when(selected, |control| control.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(study) = &mut view.grid_study
                        {
                            study.page = page;
                            cx.notify();
                        }
                    }))
            })))
    }

    fn show_error(&mut self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let mut detail = error.to_string();
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = FIELD_NAMES.iter().position(|(_, _, key)| key == path)
            {
                self.page = StudyPage::Setup;
                self.fields[index].focus(window, cx);
            }
            else if self.recording.focus_error(path, window, cx)
            {
                self.page = StudyPage::Recording;
            }
            else if self.criteria.focus_error(path, window, cx)
            {
                self.page = StudyPage::Criteria;
            }
            detail.push_str(&format!(" · {path}"));
        }
        self.error = Some(detail);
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
    pub(super) fn open_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some((revision, condition)) = self.conditions.as_ref().and_then(|view| view.revision().zip(view.selected)) else
        {
            return;
        };
        if self.grid_study.is_none()
        {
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

    /// @brief 보존한 초안으로 돌아갈 때 첫 입력에 키보드 초점을 복원한다.
    pub(in crate::workspace) fn return_to_grid_study(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.pane = Pane::GridStudy;
        self.scroll.set_offset(Default::default());
        if let Some(study) = &self.grid_study
        {
            study.fields[0].focus(window, cx);
        }
        cx.notify();
    }

    fn add_study_level(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = self.grid_study.as_mut().filter(|study| study.levels.len() < 6)
        {
            let field = GridStudy::level(study.levels.len(), String::new(), &self.scroll, window, cx);
            field.focus(window, cx);
            study.levels.push(field);
            cx.notify();
        }
    }

    fn remove_study_level(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(study) = self.grid_study.as_mut().filter(|study| study.levels.len() > 1)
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
        if let Some(study) = &mut self.grid_study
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
        let checked = study.values(cx).and_then(|input| {
            let pending = self.project.begin_desktop_study(study.revision, study.condition, command,
                input.specification.clone(), input.timeout)?;
            Ok((input, pending))
        });
        let (input, pending) = match checked
        {
            Ok(value) => value,
            Err(error) =>
            {
                study.show_error(&error, window, cx);
                cx.notify();
                return;
            }
        };
        study.error = None;
        study.status = PlanStatus::Checking(command);
        cx.spawn(async move |entity, cx| {
            let result = cx.background_executor().spawn(async move { pending.compute() }).await;
            let _ = entity.update(cx, |workspace, cx| {
                if let Some(study) = workspace.grid_study.as_mut().filter(|study| matches!(study.status, PlanStatus::Checking(id) if id == command))
                {
                    study.status = match result
                    {
                        Ok(plan) => PlanStatus::Ready { input, plan:Box::new(plan) },
                        Err(error) =>
                        {
                            study.error = Some(error.to_string());
                            PlanStatus::Empty
                        }
                    };
                    cx.notify();
                }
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
                        study.actions[0].focus(window, cx);
                    }
                    Err(error) => study.show_error(&error, window, cx),
                }
            }
        }
        cx.notify();
    }
}
