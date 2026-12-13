//! @brief 시나리오별 설치 조건과 변경 사유를 한글 조합을 지원하는 공통 입력기에 연결한다.

use super::model::{Fields, KEYS, Source, field};
use super::{Workspace, label, section_title};
use crate::note::Note;
use crate::workspace::scroll_focus;
use gpui::{App, Context, Div, Entity, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*};
use serde_json::Value;
use std::collections::BTreeMap;
use tracewave_core::{Error, Result};

/// @brief 각 입력란의 초점이 바뀔 때 자기 위치로 이동할 수 있도록 스크롤 연결을 유지한다.
struct Input
{
    note: Entity<Note>,
    anchor: ScrollAnchor,
    _watch: Subscription,
}

/// @brief 편집 중인 여섯 조건과 이름·사유를 저장된 값과 구분한다.
pub(super) struct Draft
{
    inputs: BTreeMap<&'static str, Input>,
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
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let watch = scroll_focus(&note.read(cx).focus.clone(), &anchor, window, cx);
            inputs.insert(key, Input
            {
                note,
                anchor,
                _watch: watch,
            });
        }
        Self
        {
            inputs,
        }
    }

    /// @brief 시나리오를 바꾸거나 편집을 재개하면 이름부터 순회할 수 있게 한다.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.inputs["name"].note.read(cx).focus.clone().focus(window, cx);
    }

    /// @brief IME 조합 중인 입력이 남아 있으면 명령을 발행하지 않는다.
    pub(super) fn current(&self, cx: &App) -> Result<Fields>
    {
        let committed = |key: &str|
        {
            self.inputs[key].note.read(cx).committed_value().map(str::to_owned)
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

    /// @brief 스크롤 위치는 각 입력란에 독립적으로 연결한다.
    fn input(&self, key: &str) -> Stateful<Div>
    {
        let input = &self.inputs[key];
        div().id(format!("installation-row-{key}")).min_w_0().w_full()
            .anchor_scroll(Some(input.anchor.clone())).child(input.note.clone())
    }

    /// @brief 방향과 환경, 온도와 습도는 창이 충분히 넓을 때만 좌우로 배치한다.
    pub(super) fn form(&self, compact: bool) -> Div
    {
        let pair = |left: &str, right: &str|
        {
            let row = div().w_full().flex().gap_2();
            if compact
            {
                row.flex_col().child(self.input(left)).child(self.input(right))
            }
            else
            {
                row.child(self.input(left).flex_1()).child(self.input(right).flex_1())
            }
        };
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("설치 조건 입력"))
            .child(label("installation-hint", "조건을 비우면 미정으로 저장됩니다. 습도는 0~100%입니다.".to_owned()))
            .child(self.input("name"))
            .child(pair("environment", "orientation"))
            .child(pair("temperature", "humidity"))
            .child(self.input("fabrication_mounting"))
            .child(self.input("measurement_calibration"))
            .child(self.input("reason"))
    }
}
