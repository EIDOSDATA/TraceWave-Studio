//! @brief 검사 종류와 범위가 일치하는 목록과 현재 선택한 원문 하나만 유지한다.

use super::{Uuid, Value, uuid};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use tracewave_core::{DesktopRuleInput, Error, Project, Result};

#[cfg(test)]
mod tests;

/// @brief 원문과 그 개정에서만 유효한 부가 자료를 함께 읽는다.
type Reader<T> = fn(&Project, &str) -> Result<(Value, T)>;

/// @brief 색인이나 개별 원문을 읽지 못해도 제약 입력의 오류와 구분한다.
pub(super) struct CheckHistory<T = ()>
{
    entries: Vec<Value>,
    position: usize,
    reader: Reader<T>,
    pub(super) report: Option<Value>,
    pub(super) evidence: Option<T>,
    pub(super) warning: Option<String>,
}

impl CheckHistory
{
    /// @brief 선택한 목표의 기판·매개변수 검사만 찾는다.
    pub(super) fn open(project: &Project, target: Uuid) -> Self
    {
        let scope = json!({"inclusion":"all", "target_ids":[target], "manufacturing_profile_id":null});
        Self::open_scope(project, "target", scope, plain_report)
    }

    /// @brief 기대 연결은 목표 유무에 관계없이 선택한 도체 범위의 검사만 찾는다.
    pub(super) fn connections(project: &Project, inclusion: &str) -> Self
    {
        let scope = json!({"inclusion":inclusion, "target_ids":[], "manufacturing_profile_id":null});
        Self::open_scope(project, "connections", scope, plain_report)
    }
}

impl CheckHistory<Value>
{
    /// @brief 제조 규칙 ID와 도체 범위가 같은 검사에서 당시의 표시 단위와 출처를 복원한다.
    pub(super) fn manufacturing(project: &Project, profile: Uuid, inclusion: &str) -> Self
    {
        let scope = json!({"inclusion":inclusion, "target_ids":[], "manufacturing_profile_id":profile});
        Self::open_scope(project, "manufacturing", scope, Project::desktop_saved_manufacturing_result)
    }
}

/// @brief 통합 검사 행의 해시와 해당 저장 개정에서만 유효한 편집 경로를 연결한다.
pub(super) type RuleInputs = BTreeMap<String, DesktopRuleInput>;

impl CheckHistory<RuleInputs>
{
    /// @brief 코어의 전체 목표 검사는 저장된 목표 ID 집합으로 정규화된다.
    pub(super) fn integrated(project: &Project, target: Option<Uuid>, inclusion: &str) -> Self
    {
        let targets = match target
        {
            Some(id) => json!([id]),
            None => match project.read_revision(project.saved_revision())
            {
                Ok(document) =>
                {
                    let ids = super::rows(&document["targets"]).iter().filter_map(|row| row["id"].as_str())
                        .collect::<BTreeSet<_>>();
                    json!(ids)
                }
                Err(error) =>
                {
                    let mut history = Self::empty(Project::desktop_saved_rule_results);
                    history.warning = Some(format!("저장 개정의 검사 목표를 확인할 수 없습니다. {error}"));
                    return history;
                }
            },
        };
        let scope = json!({"inclusion":inclusion, "target_ids":targets, "manufacturing_profile_id":null});
        Self::open_scope(project, "integrated", scope, Project::desktop_saved_rule_results)
    }
}

impl<T> CheckHistory<T>
{
    /// @brief 검사 대상이 아직 선택되지 않은 화면에는 빈 목록을 제공한다.
    pub(super) fn empty(reader: Reader<T>) -> Self
    {
        Self { entries: Vec::new(), position: 0, reader, report: None, evidence: None, warning: None }
    }

    /// @brief 저장 개정의 검사를 우선하고 해당 개정을 검사한 적이 없으면 마지막 검사를 연다.
    fn open_scope(project: &Project, kind: &str, scope: Value, reader: Reader<T>) -> Self
    {
        let mut history = Self::empty(reader);
        match project.desktop_rule_history()
        {
            Ok(entries) =>
            {
                history.entries = entries.into_iter().filter(|entry|
                {
                    entry["kind"] == kind && entry["scope"] == scope
                }).collect();
                if !history.entries.is_empty()
                {
                    let saved = project.saved_revision();
                    let position = history.entries.iter().rposition(|entry| uuid(&entry["revision_id"]) == Some(saved))
                        .unwrap_or(history.entries.len() - 1);
                    history.select(project, position);
                }
            }
            Err(error) => history.warning = Some(format!("검사 목록을 열 수 없습니다. {error}")),
        }
        history
    }

    /// @brief 이전·다음 버튼은 최초 기록 순서의 위치를 사용한다.
    pub(super) fn position(&self) -> (usize, usize)
    {
        (self.position, self.entries.len())
    }

    /// @brief 같은 개정이라도 검사 원문이 바뀌면 이전 화면의 동작을 구별한다.
    pub(super) fn report_id(&self) -> Option<&str>
    {
        self.entries.get(self.position)?["report_id"].as_str()
    }

    /// @brief 버튼을 그릴 때의 원문과 현재 검사가 같을 때만 인접 이력을 연다.
    pub(super) fn move_from(&mut self, project: &Project, source: &str, destination: usize) -> bool
    {
        if self.report_id() != Some(source) || self.position.abs_diff(destination) != 1
            || destination >= self.entries.len()
        {
            return false;
        }
        let from = &self.entries[self.position];
        let to = &self.entries[destination];
        if from["scope"] != to["scope"] || from["kind"] != to["kind"]
        {
            return false;
        }
        self.select(project, destination);
        true
    }

    /// @brief 읽지 못한 원문을 다른 개정의 판정으로 대체하지 않고 이웃 항목으로 이동을 허용한다.
    pub(super) fn select(&mut self, project: &Project, position: usize)
    {
        let Some(entry) = self.entries.get(position) else
        {
            return;
        };
        self.position = position;
        match read_report(project, entry, self.reader)
        {
            Ok((report, evidence)) =>
            {
                self.report = Some(report);
                self.evidence = Some(evidence);
                self.warning = None;
            }
            Err(error) =>
            {
                self.report = None;
                self.evidence = None;
                self.warning = Some(format!("검사 원문을 열 수 없습니다. {error}"));
            }
        }
    }
}

/// @brief 추가 입력 자료가 없는 기판·매개변수·기대 연결 검사는 원문만 읽는다.
fn plain_report(project: &Project, id: &str) -> Result<(Value, ())>
{
    Ok((project.desktop_rule_report(id)?, ()))
}

/// @brief 코어의 해시 검증 뒤에도 화면을 열 때의 범위와 개정이 같은지 대조한다.
fn read_report<T>(project: &Project, entry: &Value, reader: Reader<T>) -> Result<(Value, T)>
{
    let id = entry["report_id"].as_str().ok_or(Error::Integrity("검사 보고서 ID가 없습니다."))?;
    let (report, evidence) = reader(project, id)?;
    if uuid(&report["project_id"]) != Some(project.id()) || report["revision_id"] != entry["revision_id"]
        || report["revision_hash"] != entry["revision_hash"] || report["scope"] != entry["scope"]
    {
        return Err(Error::Integrity("선택한 검사의 프로젝트, 개정 또는 범위가 다릅니다."));
    }
    Ok((report, evidence))
}
