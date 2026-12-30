//! @brief 저장 개정과 등록된 미저장 개정을 쓰기 없이 대조한다.

use super::{DesktopProjectHeader, STATE_FILE, editor_read::display_quantity, read_bounded, solver_evidence_sources::changed_fields};
use crate::{Error, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use uuid::Uuid;

mod copy;
mod authority;
mod work;

pub use authority::{DesktopEditAuthority, DesktopRecoveredEdit, DesktopRequestSource};
pub use work::{DesktopRecoveryJob, DesktopRecoveryWork};

const CHANGE_ROWS: usize = 24;
const OBJECTS: [(&str, &str); 6] = [
    ("geometry", "도형"), ("stackup", "층"), ("materials", "재료"),
    ("nets", "네트"), ("ports", "급전"), ("targets", "목표"),
];

/// @brief 검증한 저장 개정의 원본 식별자와 기록 시각이다.
#[derive(Clone, PartialEq, Eq)]
pub struct DesktopRecoveryRevision
{
    pub id: Uuid,
    sha256: String,
    pub name: String,
    pub modified_at: Option<String>,
}

/// @brief 같은 입력이 두 개정에서 갖는 원래 값을 표시한다.
#[derive(Clone, PartialEq, Eq)]
pub struct DesktopRecoveryChange
{
    pub field: String,
    pub saved: String,
    pub candidate: String,
}

/// @brief 현재 등록 개정이 저장본과 다른 경우의 조회 결과다.
#[derive(Clone, PartialEq, Eq)]
pub enum DesktopRecoveryCandidate
{
    Absent,
    Unreadable { id: Uuid, error: String },
    Verified { revision: DesktopRecoveryRevision, changes: Vec<DesktopRecoveryChange>, count: usize },
}

/// @brief 한 번 읽은 상태에 등록된 정상 저장본과 후보를 검증한 조회 결과다.
#[derive(Clone)]
pub struct DesktopRecoveryPreview
{
    project: Uuid,
    head_hash: Option<String>,
    pub saved: DesktopRecoveryRevision,
    pub candidate: DesktopRecoveryCandidate,
    pub work: std::result::Result<DesktopRecoveryWork, String>,
}

impl DesktopRecoveryPreview
{
    /// @brief 읽지 못한 후보의 오류 문구가 같아도 등록 해시가 달라지면 검토를 다시 받아야 한다.
    pub fn same_reviewed_revisions(&self, other: &Self) -> bool
    {
        self.project == other.project && self.head_hash == other.head_hash
            && self.saved == other.saved && self.candidate == other.candidate
    }

    /// @brief 프로젝트를 쓰기 모드로 열지 않고 두 원본의 해시와 차이를 확인한다.
    pub fn read(path: &Path) -> Result<Self>
    {
        let raw = read_bounded(&path.join(STATE_FILE))?;
        let state = DesktopProjectHeader::parse(&raw)?;
        let saved = state.read_document(path, state.saved)?;
        let candidate = if state.saved == state.head
        {
            DesktopRecoveryCandidate::Absent
        }
        else
        {
            match state.read_document(path, state.head).and_then(|document| {
                let hash = state.revisions[&state.head].sha256.clone();
                Ok((revision(state.head, hash, &document)?, document))
            })
            {
                Ok((revision, document)) =>
                {
                    let changes = compare(&saved, &document);
                    DesktopRecoveryCandidate::Verified { revision, changes: changes.rows, count: changes.count }
                }
                Err(error) => DesktopRecoveryCandidate::Unreadable { id: state.head, error: error.to_string() },
            }
        };
        let hash = state.revisions[&state.saved].sha256.clone();
        let head_hash = state.revisions.get(&state.head).map(|revision| revision.sha256.clone());
        let work = DesktopRecoveryWork::read(&raw).map_err(|error| error.to_string());
        Ok(Self { project: state.project_id, head_hash, saved: revision(state.saved, hash, &saved)?, candidate, work })
    }
}

fn revision(id: Uuid, sha256: String, document: &Value) -> Result<DesktopRecoveryRevision>
{
    let name = document["metadata"]["name"].as_str().ok_or(Error::Schema("프로젝트 이름이 필요합니다."))?.to_owned();
    let modified_at = document["metadata"]["modified_at"].as_str().map(str::to_owned);
    Ok(DesktopRecoveryRevision { id, sha256, name, modified_at })
}

#[derive(Default)]
struct Changes
{
    rows: Vec<DesktopRecoveryChange>,
    count: usize,
}

impl Changes
{
    fn push(&mut self, field: String, saved: Option<&Value>, candidate: Option<&Value>)
    {
        self.count += 1;
        if self.rows.len() < CHANGE_ROWS
        {
            self.rows.push(DesktopRecoveryChange {field, saved: display(saved), candidate: display(candidate)});
        }
    }
}

fn compare(saved: &Value, candidate: &Value) -> Changes
{
    let mut changes = Changes::default();
    for (key, title) in OBJECTS
    {
        if saved.get(key) == candidate.get(key)
        {
            continue;
        }
        match (by_id(&saved[key]), by_id(&candidate[key]))
        {
            (Some(before), Some(after)) => compare_objects(title, &before, &after, &mut changes),
            _ => changes.push(title.to_owned(), saved.get(key), candidate.get(key)),
        }
    }
    for key in changed_fields(&saved["metadata"], &candidate["metadata"])
    {
        if key != "modified_at"
        {
            let label = match key.as_str()
            {
                "name" => "프로젝트 이름".to_owned(),
                "description" => "프로젝트 설명".to_owned(),
                _ => format!("프로젝트 정보 · {key}"),
            };
            changes.push(label, saved["metadata"].get(&key), candidate["metadata"].get(&key));
        }
    }
    for key in changed_fields(saved, candidate)
    {
        if !matches!(key.as_str(), "metadata" | "revision_id" | "parent_revision_ids")
            && !OBJECTS.iter().any(|(collection, _)| *collection == key)
        {
            let name = if key == "board" { "기판".to_owned() } else { key.clone() };
            changes.push(name, saved.get(&key), candidate.get(&key));
        }
    }
    changes
}

fn by_id(value: &Value) -> Option<BTreeMap<&str, &Value>>
{
    let rows = value.as_array()?;
    let indexed: Option<BTreeMap<_, _>> = rows.iter().map(|row| Some((row["id"].as_str()?, row))).collect();
    indexed.filter(|rows_by_id| rows_by_id.len() == rows.len())
}

fn compare_objects(title: &str, saved: &BTreeMap<&str, &Value>, candidate: &BTreeMap<&str, &Value>, changes: &mut Changes)
{
    let ids: BTreeSet<_> = saved.keys().chain(candidate.keys()).copied().collect();
    for id in ids
    {
        let before = saved.get(id).copied();
        let after = candidate.get(id).copied();
        let name = after.or(before).and_then(|row| row["name"].as_str()).filter(|name| !name.is_empty()).unwrap_or(id);
        let object = format!("{title} · {name}");
        match (before, after)
        {
            (Some(before), Some(after)) =>
            {
                for field in changed_fields(before, after)
                {
                    let label = match field.as_str()
                    {
                        "start" => "시작점",
                        "end" => "끝점",
                        "center" => "중심",
                        "radius" => "반지름",
                        "width" => "폭",
                        "name" => "이름",
                        _ => field.as_str(),
                    };
                    changes.push(format!("{object} · {label}"), before.get(&field), after.get(&field));
                }
            }
            (before, after) => changes.push(object, before.map(|row| &row["id"]), after.map(|row| &row["id"])),
        }
    }
}

fn display(value: Option<&Value>) -> String
{
    let Some(value) = value else
    {
        return "없음".to_owned();
    };
    if let Some(quantity) = quantity(value)
    {
        return quantity;
    }
    if let Some(tuple) = value.as_array().filter(|items| (2..=3).contains(&items.len()))
        .and_then(|items| items.iter().map(quantity).collect::<Option<Vec<_>>>())
    {
        return format!("({})", tuple.join(", "));
    }
    let raw = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let mut short: String = raw.chars().take(110).collect();
    if short.len() < raw.len()
    {
        short.push('…');
    }
    short
}

fn quantity(value: &Value) -> Option<String>
{
    value.get("value_si")?;
    let (number, unit, _) = display_quantity(value, None).ok()?;
    Some(if number.is_empty() { format!("미정 ({unit})") } else { format!("{number} {unit}") })
}
