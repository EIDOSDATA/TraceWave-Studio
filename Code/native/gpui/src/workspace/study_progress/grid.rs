//! @brief 진행 중인 전계 연구의 봉인 계획을 선택과 후보 변경 시점에만 다시 읽는다.

mod table;
#[cfg(test)]
mod tests;

use super::{Project, Uuid, Value, entries, identity, message};
use gpui::{Div, Role, Stateful, prelude::*, rgb};

/// @brief 계획 파일과 수치가 모두 일치할 때만 표와 요약에 사용할 수 있다.
#[derive(Default)]
pub(super) struct Grid
{
    checked: Option<Result<Value, String>>,
}

impl Grid
{
    /// @brief 같은 연구를 다시 눌러도 디스크에서 원문을 다시 읽는다.
    pub(super) fn select(&mut self, project: &Project, id: Uuid) -> bool
    {
        self.checked = None;
        let Ok(report) = project.desktop_study_progress(id) else
        {
            return false;
        };
        self.update(project, id, &report);
        self.accepts(&report)
    }

    /// @brief 새 격자가 생기거나 연구가 멈출 때 대조한다. 작업 이벤트마다 계획을 읽지 않는다.
    pub(super) fn update(&mut self, project: &Project, id: Uuid, report: &Value)
    {
        if !report["field_adaptive"].is_object()
        {
            self.checked = None;
            return;
        }
        if report["active"] == true && self.checked.is_some()
            && (self.accepts(report) || matches!(self.checked, Some(Err(_))))
        {
            return;
        }
        self.checked = Some(project.desktop_field_grid_evidence(id).map_err(|error| error.to_string()));
    }

    /// @brief 등록한 연구와 순서가 달라진 계획의 수치를 다른 수준에 붙이지 않는다.
    fn rows(&self, report: &Value) -> Option<&[Value]>
    {
        let evidence = self.checked.as_ref()?.as_ref().ok()?;
        let actual = entries(&evidence["cases"]);
        let expected = entries(&report["cases"]);
        if !report["field_adaptive"].is_object() || identity(&report["study_id"]).is_none()
            || evidence["study_id"] != report["study_id"] || expected.is_empty() || actual.len() != expected.len()
        {
            return None;
        }
        let same = actual.iter().zip(expected).all(|(row, case)|
        {
            row["plan_sha256"].as_str().is_some_and(|hash| hash.len() == 64)
                && row["plan_sha256"] == case["plan_sha256"]
                && row["grid_points"].as_u64().is_some_and(|n| n > 0)
                && row["estimated_memory_bytes"].as_u64().is_some_and(|n| n > 0)
        });
        same.then_some(actual)
    }

    /// @brief 손상된 계획의 신규 실행과 재개를 막는다. 실행 중인 작업의 취소는 별도로 유지한다.
    pub(super) fn accepts(&self, report: &Value) -> bool
    {
        !report["field_adaptive"].is_object() || self.rows(report).is_some()
    }

    /// @brief 전체 표에 적용하는 올림 단위와 최신 후보의 정확한 추정치를 함께 표시한다.
    pub(super) fn caption(&self, report: &Value) -> Option<Stateful<Div>>
    {
        if !report["field_adaptive"].is_object()
        {
            return None;
        }
        if let Some(rows) = self.rows(report)
        {
            let summary = summary(rows)?;
            return Some(message("study-progress-grid-summary", Role::Status, summary)
                .text_sm().text_color(rgb(0x334e68)));
        }
        let notice = "격자 계획을 확인할 수 없습니다. 원문을 복원한 뒤 위 목록에서 이 연구를 다시 선택하세요.";
        let alert = message("study-progress-grid-error", Role::Alert, notice.to_owned())
            .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e));
        let detail = match &self.checked
        {
            Some(Err(error)) => error.as_str(),
            _ => "선택한 연구와 격자 계획의 순서 또는 내용이 바뀌었습니다.",
        };
        Some(crate::tool_icons::hint(alert, "격자 계획 확인", detail, None))
    }
}

/// @brief 기준 대비 변화량과 최신 계획의 바이트 수는 반올림 전 값으로 계산한다.
fn summary(rows: &[Value]) -> Option<String>
{
    let first = rows.first()?["grid_points"].as_u64()?;
    let latest = rows.last()?;
    let points = latest["grid_points"].as_u64()?;
    let bytes = digits(latest["estimated_memory_bytes"].as_u64()?);
    let change = if rows.len() == 1
    {
        "기준 격자".to_owned()
    }
    else
    {
        let delta = digits(points.abs_diff(first));
        match points.cmp(&first)
        {
            std::cmp::Ordering::Greater => format!("기준보다 격자점 {delta}개 증가"),
            std::cmp::Ordering::Less => format!("기준보다 격자점 {delta}개 감소"),
            std::cmp::Ordering::Equal => "기준과 같은 격자점 수".to_owned(),
        }
    };
    Some(format!("{change} · 최신 계획 {bytes}바이트 예상 · 표는 MiB 단위로 올림"))
}

/// @brief 큰 정수의 자릿수를 세 자리씩 묶되 원래 정밀도를 유지한다.
fn digits(value: u64) -> String
{
    let mut text = value.to_string();
    let mut index = text.len();
    while index > 3
    {
        index -= 3;
        text.insert(index, ',');
    }
    text
}
