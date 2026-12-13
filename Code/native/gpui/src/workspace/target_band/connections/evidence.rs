//! @brief 선택한 검사의 기대 관계와 실제 연결 성분을 해당 개정의 근거로 해석한다.

use super::{rows, text, uuid};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 범위나 검사 이력이 바뀌면 이전 도체 버튼과 쪽 이동 요청을 폐기한다.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Selection
{
    pub revision: Uuid,
    rule: Uuid,
    scope: &'static str,
}

impl Selection
{
    /// @brief 규칙 ID와 양단, 기대 관계, 검사 개정과 도체 범위를 확인한 뒤 이동을 허용한다.
    pub(super) fn read(report: &Value, record: &Value) -> Option<Self>
    {
        row_for(report, record)?;
        let scope = super::super::RULE_INCLUSIONS.into_iter().find(|(key, _)|
        {
            report["scope"]["inclusion"] == *key
        })?.0;
        Some(Self
        {
            revision: uuid(&report["revision_id"])?,
            rule: uuid(&record["id"])?,
            scope,
        })
    }
}

/// @brief 현재 저장 규칙과 동일한 개정의 검사만 표와 2D 이동에 연결한다.
pub(super) fn current<'a>(report: Option<&'a Value>, saved: &Value, clean: bool) -> Option<&'a Value>
{
    report.filter(|value| clean && uuid(saved).is_some() && value["revision_id"] == *saved)
}

/// @brief 검사 행 상한 뒤에 남은 문제 행도 확인하고 규칙 ID로 중복을 제거한다.
pub(super) fn recorded(report: &Value) -> Vec<&Value>
{
    let mut seen = BTreeSet::new();
    rows(&report["checks"]).iter().chain(rows(&report["issues"])).filter(|row|
    {
        uuid(&row["details"]["connection_id"]).is_some_and(|id| seen.insert(id))
    }).collect()
}

/// @brief 연결 ID가 같더라도 기대 관계와 양단이 다른 판정은 현재 규칙에 붙이지 않는다.
pub(super) fn row_for<'a>(report: &'a Value, record: &Value) -> Option<&'a Value>
{
    let id = record["id"].as_str()?;
    let ends = &report["connection_evidence"][id]["object_ids"];
    if ends.as_array()?.len() != 2 || ends[0] != record["endpoints"][0]["id"] || ends[1] != record["endpoints"][1]["id"]
    {
        return None;
    }
    let expected = format!("expected_{}", record["kind"].as_str()?);
    rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row|
    {
        row["details"]["connection_id"] == id && row["rule"] == expected
    })
}

/// @brief 판정이 생략된 행은 실제 미평가와 구분한다.
pub(super) fn status(row: &Value) -> &'static str
{
    match row["status"].as_str()
    {
        Some("passed") => "만족",
        Some("failed") => "위반",
        Some("not_evaluated") => "미평가",
        Some("not_applicable") => "적용 안 함",
        _ => "미기록",
    }
}

/// @brief 실제 접촉은 검사 당시의 성분 근거를 읽고 현재 기대 관계로 역산하지 않는다.
pub(super) fn contact(evidence: &Value) -> &'static str
{
    match evidence["relation"].as_str()
    {
        Some("connected") => "같은 연결 성분",
        Some("separated") => "서로 다른 연결 성분",
        Some("not_evaluated") => "연결 미정",
        _ => "성분 미기록",
    }
}

/// @brief 삭제된 규칙과 이름이 달라진 도체도 검사 당시의 ID, 이름, 기대와 실제 성분을 사용한다.
pub(super) fn historical_caption(report: &Value, row: &Value) -> String
{
    let id = text(&row["details"]["connection_id"]);
    let evidence = &report["connection_evidence"][id];
    let expected = match row["rule"].as_str()
    {
        Some("expected_connected") => "연결 필요",
        Some("expected_isolated") => "의도적 분리",
        Some("expected_parasitic") => "기생 도체의 DC 분리",
        _ => "기대 미정",
    };
    let [a, b] = [0, 1].map(|side|
    {
        let Some(key) = evidence["object_ids"][side].as_str() else
        {
            return "미정";
        };
        report["conductor_labels"][key].as_str().unwrap_or(key)
    });
    let actual = contact(evidence);
    let verdict = status(row);
    let reason = text(&evidence["reason"]);
    format!("{expected} · {actual} · {verdict} · 대상 A {a} · 대상 B {b}\n{reason} · 규칙 {id}")
}
