//! @brief 시나리오별 설치 조건과 변경 사유를 한글 조합을 지원하는 공통 입력기에 연결한다.

use super::model::{Fields, KEYS, Source, field};
use super::{Workspace, label, section_title};
use crate::note::Note;
use crate::scroll_target::Target;
use gpui::{App, Context, Div, Entity, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeMap;
use tracewave_core::{Error, Result};

/// @brief 각 입력란의 초점이 바뀔 때 자기 위치로 이동할 수 있도록 스크롤 연결을 유지한다.
struct Input
{
    note: Entity<Note>,
    target: Target,
    _watch: Subscription,
}

/// @brief 편집 중인 여섯 조건과 이름·사유를 저장된 값과 구분한다.
pub(super) struct Draft
{
    inputs: BTreeMap<&'static str, Input>,
    scroll: ScrollHandle,
}

/// @brief 동일한 필드 이름과 표시 단위를 입력·검토·진단에서 공유한다.
pub(super) fn caption(report: &Value, key: &str) -> String
{
    match key
    {
        "name" => "시나리오 이름".to_owned(),
        "reason" => "변경 사유".to_owned(),
        _ =>
        {
            let row = field(report, key).unwrap_or(&Value::Null);
            let title = crate::core_display::caption(key, row["label"].as_str().unwrap_or(key));
            match row["unit"].as_str()
            {
                Some("degC") => format!("{title} (°C)"),
                Some(unit) => format!("{title} ({unit})"),
                None => title.to_owned(),
            }
        }
    }
}

impl Draft
{
    /// @brief 온습도도 원래 프로젝트의 값으로 열고 기본 수치를 임의로 넣지 않는다.
    pub(super) fn new(source: &Source, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let mut inputs = BTreeMap::new();
        for (index, key) in KEYS.into_iter().chain(["reason"]).enumerate()
        {
            let title = caption(&source.report, key);
            let initial = source.fields.values.get(key).cloned().unwrap_or_default();
            let note = cx.new(|cx| Note::new(format!("installation-{key}"), title, cx)
                .with_value(initial).select_initial_value().with_tab_index(20 + index as isize));
            let target = Target::new(note.read(cx).focus.clone(), window, cx);
            let watch = cx.observe(&note, move |workspace, _, cx|
            {
                if workspace.installation_editor.as_ref().is_some_and(|editor| editor.recheck == Some(key))
                {
                    cx.notify();
                }
            });
            inputs.insert(key, Input
            {
                note,
                target,
                _watch: watch,
            });
        }
        Self
        {
            inputs,
            scroll: scroll.clone(),
        }
    }

    /// @brief 검토나 이탈 확인을 마친 뒤 가려진 원래 칸만 다시 노출한다.
    pub(super) fn focus(&self, key: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let target = &self.inputs[key].target;
        target.request();
        target.focus.focus(window, cx);
    }

    /// @brief 이탈 확인을 열기 전 초점이 입력란에 있었을 때만 해당 키를 기억한다.
    pub(super) fn focused_key(&self, window: &Window) -> Option<&'static str>
    {
        self.inputs.iter().find_map(|(&key, input)| input.target.focus.is_focused(window).then_some(key))
    }

    /// @brief 조합 중인 입력과 이 편집기에 없는 필드는 재검사하지 않는다.
    pub(super) fn committed<'a>(&self, key: &str, cx: &'a App) -> Option<&'a str>
    {
        self.inputs.get(key)?.note.read(cx).committed_value()
    }

    /// @brief 수치 오류에 한해서 기존 숫자 전체를 바로 교체할 수 있게 한다.
    pub(super) fn correct(&self, key: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.focus(key, window, cx);
        if matches!(key, "temperature" | "humidity")
        {
            self.inputs[key].note.update(cx, |note, cx| note.select_for_correction(window, cx));
        }
    }

    /// @brief IME 조합 중인 입력이 남아 있으면 명령을 발행하지 않는다.
    pub(super) fn current(&self, cx: &App) -> Result<Fields>
    {
        let committed = |key: &str|
        {
            self.committed(key, cx).map(str::to_owned)
                .ok_or(Error::Conflict("한글 조합을 확정하거나 취소하고 검토하십시오."))
        };
        let mut values = BTreeMap::new();
        for key in KEYS
        {
            values.insert(key, committed(key)?);
        }
        Ok(Fields
        {
            values,
            reason: committed("reason")?,
        })
    }

    /// @brief 초점이 가려진 만큼만 스크롤해 작은 창에서도 후보 이름과 활성 상태가 함께 보이게 한다.
    fn input(&self, key: &str, invalid: Option<&str>) -> Div
    {
        let input = &self.inputs[key];
        let row = div().id(format!("installation-row-{key}")).min_w_0().w_full()
            .child(input.note.clone())
            .when(invalid == Some(key), |row| row
                .border_l_2().border_color(rgb(0x942b1b)).pl_1().bg(rgb(0xffeeee))
                .child(label(format!("installation-warning-{key}"), "입력 확인".to_owned())
                    .text_color(rgb(0x942b1b))));
        input.target.track(&self.scroll, row)
    }

    /// @brief 방향과 환경, 온도와 습도는 창이 충분히 넓을 때만 좌우로 배치한다.
    pub(super) fn form(&self, compact: bool, invalid: Option<&str>) -> Div
    {
        let input = |key: &str| self.input(key, invalid);
        let pair = |left: &str, right: &str|
        {
            let row = div().w_full().flex().gap_2();
            if compact
            {
                row.flex_col().child(input(left)).child(input(right))
            }
            else
            {
                row.child(input(left).flex_1()).child(input(right).flex_1())
            }
        };
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("설치 조건 입력"))
            .child(label("installation-hint", "조건을 비우면 미정으로 저장됩니다. 습도는 0~100%입니다.".to_owned()))
            .child(input("name"))
            .child(pair("environment", "orientation"))
            .child(pair("temperature", "humidity"))
            .child(input("fabrication_mounting"))
            .child(input("measurement_calibration"))
            .child(input("reason"))
    }
}
