//! @brief 현재 연구에서 수준별로 고른 원본과 봉인 정보, 실제 기록 주파수만 보관한다.

use super::{Project, StudyPower, StudyProgress};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 전력값은 저장하지 않고 같은 실행을 다시 읽는 데 필요한 근거만 유지한다.
struct Choice
{
    run: Uuid,
    source: Value,
    pin: Value,
    frequency: Option<f64>,
}

#[derive(Default)]
pub(in super::super) struct PowerHistory
{
    study: Option<Uuid>,
    levels: BTreeMap<usize, Choice>,
}

impl PowerHistory
{
    /// @brief 같은 연구의 탭 복귀와 다른 연구의 새 선택을 구분한다.
    pub(in super::super) fn select(&mut self, study: Uuid)
    {
        if self.study != Some(study)
        {
            self.levels.clear();
            self.study = Some(study);
        }
    }

    /// @brief 검증을 통과한 수준의 선택만 갱신하고 다른 수준의 주파수는 건드리지 않는다.
    pub(super) fn remember(&mut self, power: &StudyPower)
    {
        if self.study == Some(power.study)
        {
            self.levels.insert(power.candidate, Choice
            {
                run: power.run,
                source: power.report["source"].clone(),
                pin: power.report["pin"].clone(),
                frequency: power.frequency,
            });
        }
    }

    /// @brief 바뀐 연구나 실행은 새 표본의 첫 주파수로 대체하지 않는다.
    fn previous(&self, study: Uuid, candidate: usize, run: Uuid) -> Result<Option<&Choice>, String>
    {
        let choice = self.levels.get(&candidate);
        if self.study != Some(study) || choice.is_some_and(|saved| saved.run != run)
        {
            return Err("연구 또는 수준의 결과가 변경되어 이전 주파수를 복원할 수 없습니다.".to_owned());
        }
        Ok(choice)
    }

    /// @brief 첫 조회에서만 원본을 찾고 이후에는 저장해 둔 봉인으로 코어에서 전력 표를 다시 읽는다.
    fn load(&self, project: &Project, study: Uuid, candidate: usize, run: Uuid, requested: Option<f64>)
        -> Result<StudyPower, String>
    {
        let previous = self.previous(study, candidate, run)?;
        let mut power = StudyPower
        {
            study, candidate, run,
            frequency: None,
            report: Value::Null,
        };
        let progress = project.desktop_study_progress(study).map_err(|error| error.to_string())?;
        if !power.matches(&progress)
        {
            return Err("연구 또는 사례 결과가 달라졌습니다. 전력 수지를 다시 선택하십시오.".to_owned());
        }
        let report = if let Some(saved) = previous
        {
            project.read_pinned_metrics(&saved.source, &saved.pin)
        }
        else
        {
            let source = json!({"kind":"solver","artifact_id":run});
            let detail = project.describe_result(&source).map_err(|error| error.to_string())?;
            project.read_pinned_metrics(&detail["source"], &detail["pin"])
        }.map_err(|error| error.to_string())?;
        power.restore(previous, report, requested)?;
        Ok(power)
    }
}

impl StudyPower
{
    /// @brief 원본과 봉인을 먼저 대조하고 행 순서와 무관하게 선택한 주파수를 찾는다.
    fn restore(&mut self, previous: Option<&Choice>, report: Value, requested: Option<f64>) -> Result<(), String>
    {
        if let Some(saved) = previous
            && (saved.source != report["source"] || saved.pin != report["pin"])
        {
            return Err("선택한 연구 결과의 원본 또는 봉인 정보가 다릅니다.".to_owned());
        }
        self.frequency = requested.or_else(|| previous.and_then(|saved| saved.frequency));
        self.replace_report(report)
    }
}

impl StudyProgress
{
    /// @brief 읽기에 실패하면 잘못된 전력 표를 숨기고 원본 복구 후 같은 선택을 다시 검사한다.
    pub(in super::super) fn read_power(&mut self, project: &Project, study: Uuid, candidate: usize, run: Uuid,
        requested: Option<f64>)
    {
        match self.power_history.load(project, study, candidate, run, requested)
        {
            Ok(power) =>
            {
                self.power_history.remember(&power);
                self.power = Some(power);
                self.error = None;
            }
            Err(error) =>
            {
                self.power = None;
                self.error = Some(format!("전력 수지를 열 수 없습니다. 원본을 확인하고 해당 수준을 다시 선택하세요. {error}"));
            }
        }
    }
}
