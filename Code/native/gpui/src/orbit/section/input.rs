//! @brief 절단축의 편집값, 마지막 적용 위치와 조합 중인 입력을 분리한다.

use super::*;
use crate::core_display::coordinate_text;
use uuid::Uuid;

/// @brief 같은 축을 연속으로 편집하는 동안에만 같은 단면 조작을 받는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct AxisVisit
{
    pub(super) axis: Axis,
    pub(super) id: Uuid,
}

impl AxisVisit
{
    /// @brief 같은 실행과 축으로 돌아와도 이전 입력란과 명령 경로를 다시 사용하지 않는다.
    pub(super) fn new(axis: Axis) -> Self
    {
        Self { axis, id: Uuid::new_v4() }
    }

    /// @brief 다른 축으로 옮기거나 숨겼던 단면을 다시 연 경우에만 명령을 만료한다.
    pub(super) fn update(&mut self, axis: Axis, visible: bool)
    {
        if !visible || self.axis != axis
        {
            *self = Self::new(axis);
        }
    }
}

pub(super) struct Position
{
    pub(super) note: Entity<Note>,
    pub(super) reveal: FocusTarget,
    pub(super) error: Option<String>,
    _change: Subscription,
}

impl Position
{
    /// @brief 축을 바꿀 때 원문과 커서를 덮어쓰지 않도록 독립적인 세 입력을 유지한다.
    pub(super) fn new(
        index: usize, value: f64, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        let note = cx.new(|cx|
        {
            let mut note = Note::new("cad-section-position", "절단 위치 (mm)", cx)
                .with_tab_index(63).with_value(value.to_string());
            note.dock_in_header(cx);
            note
        });
        let reveal = FocusTarget::for_input(note.read(cx).focus.clone(), window, cx);
        let mut previous = Some(value.to_string());
        let change = cx.observe(&note, move |workspace, field, cx|
        {
            let current = field.read(cx).committed_value();
            if current == previous.as_deref()
            {
                return;
            }
            previous = current.map(str::to_owned);
            if let Some(section) = workspace.orbit.as_mut().and_then(|orbit| orbit.section.as_mut())
                && section.inputs[index].note == field
            {
                section.inputs[index].error = None;
                cx.notify();
            }
        });
        Self { note, reveal, error: None, _change: change }
    }

    pub(super) fn value(&self, low: f64, high: f64, cx: &Context<Workspace>) -> Option<f64>
    {
        parse(self.note.read(cx).committed_value()?, low, high)
    }
}

/// @brief 단위는 봉인한 mm 좌표계와 같으며 유한수와 실제 범위의 양 끝을 포함한다.
fn parse(raw: &str, low: f64, high: f64) -> Option<f64>
{
    raw.trim().parse::<f64>().ok().filter(|value| value.is_finite() && (low..=high).contains(value))
}

#[derive(Clone, Copy)]
pub(super) enum Command
{
    Axis(Axis),
    Apply,
    Side(bool),
    Preview,
}

impl SectionView
{
    /// @brief IME가 아직 보고하지 않은 값을 변경이나 닫기로 소실하지 않는다.
    pub(super) fn ready(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let input = &mut self.inputs[self.visit.axis.index()];
        if input.note.read(cx).committed_value().is_some()
        {
            return true;
        }
        input.error = Some("절단 위치의 문자 조합을 먼저 마치십시오.".to_owned());
        self.focus_input(window, cx);
        cx.notify();
        false
    }

    fn change(&mut self, command: Command, envelope: Envelope, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if !self.ready(window, cx)
        {
            return;
        }
        let index = self.visit.axis.index();
        let (low, high) = (envelope.low[index], envelope.high[index]);
        let input = &mut self.inputs[index];
        let value = input.value(low, high, cx);
        match command
        {
            Command::Axis(axis) => self.visit.update(axis, true),
            Command::Side(high) => self.keep_high = high,
            Command::Preview if self.preview || value == Some(self.positions[index]) =>
            {
                self.preview = !self.preview;
            }
            Command::Preview =>
            {
                input.error = Some("입력 중인 절단 위치를 먼저 적용하십시오.".to_owned());
                self.focus_input(window, cx);
            }
            Command::Apply =>
            {
                if let Some(value) = value
                {
                    self.positions[index] = value;
                    input.error = None;
                }
                else
                {
                    input.error = Some(format!("{}에서 {} mm 사이로 입력하세요.",
                        coordinate_text(low), coordinate_text(high)));
                    self.focus_input(window, cx);
                }
            }
        }
    }
}

impl Workspace
{
    /// @brief 이 조작으로는 CAD 작업이나 설계 변경을 발행하지 않는다.
    pub(super) fn change_cut(&mut self, visit: AxisVisit, command: Command, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit && let Some(view) = &mut orbit.section
            && view.visit == visit
        {
            view.change(command, orbit.envelope, window, cx);
            orbit.refresh_section(cx);
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 연속 재배치는 명령을 유지하고 축 왕복 또는 닫기 후 복귀는 같은 축이라도 다시 부여한다.
    #[test]
    fn cut_commands_expire_when_switching_axes_or_reopening()
    {
        let first = AxisVisit::new(Axis::X);
        let mut active = first;
        active.update(Axis::X, true);
        assert!(active == first);
        active.update(Axis::Z, true);
        assert!(active.axis == Axis::Z);
        assert_ne!(first.id, active.id);
        active.update(Axis::X, true);
        assert_ne!(first.id, active.id);
        let second = active;
        active.update(Axis::X, false);
        assert_ne!(second.id, active.id);
        assert!(active.axis == Axis::X);
    }

    /// @brief 실제 X·Z 좌표의 양 끝과 범위 밖, 비유한수 및 잘못된 단위를 구분한다.
    #[test]
    fn finite_cut_in_own_axis_bounds_only()
    {
        for value in ["-0.035", " 1.01 ", "1.035"]
        {
            assert!(parse(value, -0.035, 1.035).is_some());
        }
        for value in ["31", "-0.01", "NaN", "inf", "1e300", "", "1 mm"]
        {
            assert_eq!(parse(value, 0., 30.), None);
        }
    }
}
