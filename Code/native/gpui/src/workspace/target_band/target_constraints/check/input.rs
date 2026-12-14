//! @brief 선택한 기판 검사의 근거를 같은 목표와 같은 개정의 입력에만 연결한다.

use super::{BOARD_LIMITS, TargetConstraints, Workspace, board_rows, uuid};
use crate::workspace::control;
use gpui::{Context, Div, Window, prelude::*};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 검사 원문, 행과 편집 항목을 함께 묶어 지연된 동작의 대상을 고정한다.
#[derive(PartialEq, Eq)]
struct CheckedLimit
{
    target: Uuid,
    revision: Uuid,
    report_id: String,
    row_id: String,
    index: usize,
}

/// @brief 검사 범위와 기록된 입력 경로가 일치할 때만 해당 한계를 지정한다.
fn checked_index(row: &Value, report: &Value, target: Uuid, revision: Uuid) -> Option<usize>
{
    let key = row["rule"].as_str()?;
    let scope = json!({"inclusion": "all", "target_ids": [target], "manufacturing_profile_id": null});
    let path = format!("targets.{target}.constraints.{key}");
    if uuid(&report["revision_id"]) != Some(revision) || report["scope"] != scope
        || row["object_ids"] != json!([target]) || row["field_paths"] != json!([path])
    {
        return None;
    }
    BOARD_LIMITS.iter().position(|known| *known == key)
}

impl TargetConstraints
{
    fn selected_limit(&self) -> Option<CheckedLimit>
    {
        if self.draft.is_some() || self.parameters.is_some()
        {
            return None;
        }
        let target = uuid(&self.report["target_id"])?;
        let revision = uuid(&self.report["revision_id"])?;
        let report = self.history.report.as_ref()?;
        let row_id = self.selected_check.as_deref()?;
        let row = board_rows(report).find(|row| row["id"] == row_id)?;
        let index = checked_index(row, report, target, revision)?;
        Some(CheckedLimit
        {
            target, revision, index,
            report_id: self.history.report_id()?.to_owned(),
            row_id: row_id.to_owned(),
        })
    }

    /// @brief 미정인 한계도 값을 채워 넣지 않고 해당 항목의 입력 방식으로 이동한다.
    pub(super) fn input_button(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let link = self.selected_limit()?;
        Some(self.input_focus.track(control("target-rule-check-input", "이 한계 입력으로 이동", 145)
            .on_click(cx.listener(move |view, _, window, cx| view.open_checked_limit(&link, window, cx)))))
    }
}

impl Workspace
{
    /// @brief 저장·선택 변경 뒤에 도착한 이전 동작으로 새 초안을 덮어쓰지 않는다.
    fn open_checked_limit(&mut self, link: &CheckedLimit, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(band) = &self.target_band else
        {
            return;
        };
        if band.pending.is_some() || band.selected() != Some(link.target)
            || self.project.head() != link.revision || self.project.saved_revision() != link.revision
            || band.constraints.as_ref().and_then(TargetConstraints::selected_limit).as_ref() != Some(link)
        {
            return;
        }
        self.begin_target_constraint_edit(Some(link.index), window, cx);
    }
}

#[cfg(test)]
mod tests
{
    use super::{Uuid, checked_index, json};

    /// @brief 일치하는 규칙 이름만으로 다른 목표·개정·범위·경로로 이동할 수 없다.
    #[test]
    fn navigation_requires_the_original_target_and_field_path()
    {
        let target = Uuid::new_v4();
        let revision = Uuid::new_v4();
        let mut report = json!({"revision_id": revision, "scope": {
            "inclusion": "all", "target_ids": [target], "manufacturing_profile_id": null
        }});
        let mut row = json!({"rule": "board_thickness_max", "object_ids": [target],
            "field_paths": [format!("targets.{target}.constraints.board_thickness_max")]});
        assert_eq!(checked_index(&row, &report, target, revision), Some(3));
        assert!(checked_index(&row, &report, target, Uuid::new_v4()).is_none());
        assert!(checked_index(&row, &report, Uuid::new_v4(), revision).is_none());
        report["scope"]["inclusion"] = json!("export");
        assert!(checked_index(&row, &report, target, revision).is_none());
        report["scope"]["inclusion"] = json!("all");
        row["field_paths"][0] = json!(format!("targets.{target}.constraints.board_width_max"));
        assert!(checked_index(&row, &report, target, revision).is_none());
    }
}
