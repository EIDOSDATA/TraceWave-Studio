//! @brief 데스크톱에서 실행한 설계 검사의 범위와 원문을 저장 개정에 연결한다.
//! @details 공개 조회와 프로젝트 편집 이력은 건드리지 않는다. 목록 순서는 최초 검사 순서다.

use super::{Error, Project, Result, Uuid, Value, canonical_bytes, canonical_hash, json};
use crate::canonical::sha256;
use crate::project::{check_size, lock, read_bounded, write_atomic_state, write_immutable};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

const FOLDER: &str = "rule-reports";
const INDEX: &str = "index.json";
const PROFILE: &str = "tracewave.rule-history/1";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind
{
    Target,
    Connections,
    Manufacturing,
    Integrated,
}

/// @brief 보고서 본문과 소유 개정을 함께 대조하기 위한 목록 항목이다.
#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry
{
    report_id: String,
    kind: Kind,
    revision_id: Uuid,
    revision_hash: String,
    scope: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Index
{
    profile: String,
    project_id: Uuid,
    entries: Vec<Entry>,
}

/// @brief 다른 경로를 가리키는 링크나 일반 파일을 보고서 폴더로 사용하지 않는다.
fn exists(path: &Path, directory: bool) -> Result<bool>
{
    match fs::symlink_metadata(path)
    {
        Ok(metadata) =>
        {
            let kind = metadata.file_type();
            if (directory && !kind.is_dir()) || (!directory && !kind.is_file()) || path.canonicalize()? != path
            {
                return Err(Error::Integrity("규칙 검사 이력의 저장 위치가 올바르지 않습니다."));
            }
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// @brief 파일 이름에는 검증한 SHA-256만 사용한다.
fn report_path(folder: &Path, hash: &str) -> Result<PathBuf>
{
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Error::Integrity("규칙 검사 보고서의 식별자가 올바르지 않습니다."));
    }
    Ok(folder.join(format!("{hash}.json")))
}

impl Index
{
    /// @brief 이전 프로젝트에는 빈 목록을 제공하고 다른 프로젝트의 목록은 거절한다.
    fn load(folder: &Path, project_id: Uuid) -> Result<Self>
    {
        let path = folder.join(INDEX);
        if !exists(folder, true)? || !exists(&path, false)?
        {
            return Ok(Self { profile: PROFILE.to_owned(), project_id, entries: Vec::new() });
        }
        let index: Self = serde_json::from_slice(&read_bounded(&path)?)?;
        if index.profile != PROFILE || index.project_id != project_id
        {
            return Err(Error::Integrity("규칙 검사 목록의 버전 또는 프로젝트가 다릅니다."));
        }
        let mut seen = BTreeSet::new();
        for entry in &index.entries
        {
            report_path(folder, &entry.report_id)?;
            if !seen.insert(&entry.report_id)
            {
                return Err(Error::Integrity("규칙 검사 목록에 같은 보고서가 중복됐습니다."));
            }
        }
        Ok(index)
    }
}

impl Entry
{
    /// @brief 임의의 보고서를 접수하지 않고 코어 검사 결과의 소유자와 개정 해시를 확인한다.
    fn from_report(project: &Project, kind: Kind, report: &Value, report_id: String) -> Result<(Self, Value)>
    {
        let revision_id: Uuid = serde_json::from_value(report["revision_id"].clone())?;
        let document = project.read_revision(revision_id)?;
        let revision_hash = canonical_hash(&document)?;
        if report["profile"] != "rfad.design-checks/0.1" || report["project_id"] != json!(project.id())
            || report["revision_hash"] != revision_hash || !report["scope"].is_object()
        {
            return Err(Error::Integrity("규칙 검사 결과와 프로젝트의 저장 개정이 다릅니다."));
        }
        let entry = Self
        {
            report_id,
            kind,
            revision_id,
            revision_hash,
            scope: report["scope"].clone(),
        };
        Ok((entry, document))
    }
}

/// @brief 원문을 먼저 봉인한 뒤 색인을 원자적으로 게시한다. 중단 후 남은 같은 원문은 재사용한다.
pub(super) fn record(project: &Project, kind: Kind, report: &Value) -> Result<()>
{
    let raw = canonical_bytes(&json!({"kind": kind, "report": report}))?;
    check_size(&raw)?;
    let (entry, _) = Entry::from_report(project, kind, report, sha256(&raw))?;
    if entry.revision_id != project.saved_revision()
    {
        return Err(Error::Conflict("저장 개정이 바뀌어 검사 결과를 보존할 수 없습니다."));
    }
    let folder = project.root.join(FOLDER);
    if !exists(&folder, true)?
    {
        fs::create_dir(&folder)?;
    }
    let _guard = lock(&folder)?;
    let mut index = Index::load(&folder, project.id())?;
    let path = report_path(&folder, &entry.report_id)?;
    let previous = index.entries.iter().find(|item| item.report_id == entry.report_id);
    if exists(&path, false)?
    {
        if read_bounded(&path)? != raw
        {
            return Err(Error::Integrity("기존 검사 원문이 달라 덮어쓰지 않았습니다."));
        }
    }
    else if previous.is_some()
    {
        return Err(Error::Integrity("등록된 검사 보고서의 원문이 없습니다."));
    }
    else
    {
        write_immutable(&path, &raw)?;
    }
    if let Some(old) = previous
    {
        if old != &entry
        {
            return Err(Error::Integrity("검사 보고서 목록과 본문이 다릅니다."));
        }
        return Ok(());
    }
    index.entries.push(entry);
    write_atomic_state(&folder, INDEX, &index)
}

impl Project
{
    /// @brief 프로젝트를 다시 열어도 최초 기록 순서로 검사 종류, 개정과 범위를 조회한다.
    pub fn desktop_rule_history(&self) -> Result<Vec<Value>>
    {
        let index = Index::load(&self.root.join(FOLDER), self.id())?;
        index.entries.into_iter().map(|entry| Ok(serde_json::to_value(entry)?)).collect()
    }

    /// @brief 재계산 없이 당시의 검사 원문을 읽고 저장 개정과 본문 해시를 대조한다.
    pub fn desktop_rule_report(&self, report_id: &str) -> Result<Value>
    {
        self.read_rule_report(report_id, None).map(|(report, _)| report)
    }

    /// @brief 원문을 검증할 때 읽은 개정을 입력 경로 복원에도 그대로 사용한다.
    pub(super) fn read_rule_report(&self, report_id: &str, expected: Option<Kind>) -> Result<(Value, Value)>
    {
        let folder = self.root.join(FOLDER);
        let index = Index::load(&folder, self.id())?;
        let entry = index.entries.into_iter().find(|entry| entry.report_id == report_id)
            .ok_or(Error::Conflict("등록된 규칙 검사 보고서가 없습니다."))?;
        let path = report_path(&folder, report_id)?;
        if !exists(&path, false)?
        {
            return Err(Error::Integrity("등록된 검사 보고서의 원문이 없습니다."));
        }
        let raw = read_bounded(&path)?;
        if sha256(&raw) != entry.report_id
        {
            return Err(Error::Integrity("규칙 검사 보고서의 원문 해시가 다릅니다."));
        }
        let mut body: Value = serde_json::from_slice(&raw)?;
        let kind = serde_json::from_value(body["kind"].take())?;
        let report = body["report"].take();
        let (actual, document) = Entry::from_report(self, kind, &report, report_id.to_owned())?;
        if actual != entry
        {
            return Err(Error::Integrity("규칙 검사 목록의 대상이나 검사 범위가 다릅니다."));
        }
        if expected.is_some_and(|required| actual.kind != required)
        {
            return Err(Error::Conflict("요청한 종류의 설계 검사 보고서가 아닙니다."));
        }
        Ok((report, document))
    }
}
