//! @brief 프로젝트의 실제 해석 작업, 저장 설정, 보고서와 당시 설계를 조회한다.

use super::{Job, Operation, Project, Publication, result_catalog::{Page, Published}, solver_conditions::rows};
use crate::{Error, Result, archive::original_edit_commands, canonical_bytes, canonical_hash, physical_setup::identity};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::rc::Rc;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

mod detail;
mod entries;
mod reports;

pub(crate) const METHOD: &str = "result.project_activity";
pub(crate) const PROFILE: &str = "rfad.project-activity/0.1";
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_ORIGIN: usize = 384 * 1024;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Category
{
    All,
    Settings,
    Run,
    Report,
}

#[derive(Clone,Copy,PartialEq,Eq)]
enum Kind
{
    Condition,
    Plan,
    Prepare,
    Run,
    Result,
    Study,
    Rf,
    Handoff,
}

impl Kind
{
    const ALL: [Self;8] = [Self::Condition,Self::Plan,Self::Prepare,Self::Run,Self::Result,Self::Study,Self::Rf,Self::Handoff];

    fn name(self) -> &'static str
    {
        match self
        {
            Self::Condition => "condition",
            Self::Plan => "plan",
            Self::Prepare => "prepare",
            Self::Run => "run",
            Self::Result => "result",
            Self::Study => "study_report",
            Self::Rf => "rf_report",
            Self::Handoff => "handoff_report",
        }
    }

    fn category(self) -> Category
    {
        match self
        {
            Self::Condition | Self::Plan => Category::Settings,
            Self::Prepare | Self::Run | Self::Result => Category::Run,
            Self::Study | Self::Rf | Self::Handoff => Category::Report,
        }
    }

    fn method(self) -> &'static str
    {
        match self
        {
            Self::Plan => "solver.plan",
            Self::Prepare => "solver.prepare",
            Self::Run => "job.submit",
            _ => "",
        }
    }
}

enum Record<'a>
{
    Condition(Value),
    Job(&'a Job,Rc<Value>),
    Study(&'a super::study::Study),
    Rf(Uuid,&'a Value),
    Handoff(&'a Publication),
}

struct Entry<'a>
{
    kind: Kind,
    id: Uuid,
    row: Value,
    snapshot: Option<Value>,
    record: Record<'a>,
}

impl<'a> Entry<'a>
{
    fn recorded(kind: Kind,id: Uuid,name: &Value,state: &Value,snapshot: &Value,time: &Value,record: Record<'a>) -> Self
    {
        let row = json!({"kind":kind.name(),"id":id,"name":name,"state":state,"revision_id":snapshot["revision_id"],
            "record_revision_id":null,"snapshot_id":snapshot["snapshot_id"],"time":time});
        Self {kind,id,row,snapshot:Some(snapshot.clone()),record}
    }
}

struct Activity<'a>
{
    project: &'a Project,
    current: Value,
    results: BTreeMap<Uuid,Published<'a>>,
    plans: BTreeMap<Uuid,Rc<Value>>,
}

impl Project
{
    /// @brief 허용한 페이지와 실제 등록 프로젝트의 봉인 기록만 읽는다.
    pub(crate) fn project_activity(&self, input: &Value) -> Result<Value>
    {
        let mut activity = Activity::new(self)?;
        let mut result = match input["page"].as_str()
        {
            Some("search") if exact(input,&["page","category","revision","object","offset","limit","catalog_hash"]) =>
            {
                let category = match input["category"].as_str()
                {
                    Some("all") => Category::All,
                    Some("settings") => Category::Settings,
                    Some("run") => Category::Run,
                    Some("report") => Category::Report,
                    _ => return Err(Error::Schema("기록 검색에 사용할 종류가 다릅니다.")),
                };
                activity.search(category,query(&input["revision"])?,query(&input["object"])?,input)?
            }
            Some(page @ ("detail" | "origin" | "pin")) =>
            {
                let fields = if page == "pin" {&["page","kind","id","artifact_id"][..]} else {&["page","kind","id"][..]};
                if !exact(input,fields)
                {
                    return Err(Error::Schema("기록 조회에는 선택 페이지와 기록 종류 및 ID가 필요합니다."));
                }
                let kind = Kind::ALL.into_iter().find(|kind| input["kind"] == kind.name())
                    .ok_or(Error::Schema("지원하는 기록 종류가 아닙니다."))?;
                let id = identity(&input["id"])?;
                let pin = (page == "pin").then(|| identity(&input["artifact_id"])).transpose()?;
                activity.select(page,kind,id,pin)?
            }
            _ => return Err(Error::Schema("지원하는 기록 조회 페이지가 아닙니다.")),
        };
        if canonical_bytes(&result)?.len() > MAX_RESPONSE
        {
            return Err(Error::Resource("프로젝트 기록의 응답이 조회 상한을 초과합니다."));
        }
        result["profile"] = json!(PROFILE);
        Ok(result)
    }
}

impl<'a> Activity<'a>
{
    fn new(project: &'a Project) -> Result<Self>
    {
        let current = project.read_revision(project.head())?;
        let results = project.published_results()?.into_iter().map(|result| (result.job.run_id,result)).collect();
        Ok(Self {project,current,results,plans:BTreeMap::new()})
    }

    /// @brief 이름 조회는 당시 원본에서 공유하는 편집 화면의 탐색 목록을 사용한다.
    fn search(&mut self, category: Category, revision: String, object: String, input: &Value) -> Result<Value>
    {
        let entries = self.entries(category,None)?;
        let mut names = BTreeMap::new();
        let mut items = Vec::new();
        for mut entry in entries
        {
            if !revision.is_empty() && !["revision_id","record_revision_id","snapshot_id"].into_iter()
                .any(|key| entry.row[key].as_str().is_some_and(|id| id.contains(&revision)))
            {
                continue;
            }
            let mut matches = Vec::new();
            let mut count = 0;
            if !object.is_empty()
            {
                let key = (identity(&entry.row["revision_id"])?,entry.snapshot.as_ref()
                    .map(|snapshot| identity(&snapshot["snapshot_id"])).transpose()?);
                let matching = match names.entry(key)
                {
                    std::collections::btree_map::Entry::Occupied(value) => value.into_mut(),
                    std::collections::btree_map::Entry::Vacant(value) =>
                        value.insert(self.object_matches(&entry,&object)?),
                };
                count = matching.1;
                if count == 0
                {
                    continue;
                }
                matches.clone_from(&matching.0);
            }
            entry.row["matches"] = json!(matches);
            entry.row["match_count"] = json!(count);
            items.push(entry.row);
        }
        items.sort_by(|a,b| row_order(b).cmp(&row_order(a)));
        let page = Page::select(&items,input)?;
        let selected = page.items.to_vec();
        page.finish(selected,json!({"current_revision_id":self.project.head()}))
    }

    fn object_matches(&self, entry: &Entry, query: &str) -> Result<(Vec<Value>,usize)>
    {
        let Some(document) = self.document(entry)? else {return Ok((Vec::new(),0));};
        let model = crate::physical_setup::model(&document)?;
        let mut items = super::editor_read::editor_items(&document)?;
        let project_objects = rows(&document["targets"]).iter().chain(rows(&model["surfaces"]))
            .chain(rows(&model["parts"])).chain(rows(&model["scenarios"]));
        let mut matching = Vec::new();
        let mut count = 0;
        items.extend(project_objects.map(|row| json!({"id":row["id"],"label":row["name"]})));
        for item in items
        {
            let id = item["id"].as_str().unwrap_or_default();
            let name = item["label"].as_str().unwrap_or_default();
            if id.contains(query) || fold(name).contains(query)
            {
                if count < 3
                {
                    matching.push(json!({"id":id,"name":name}));
                }
                count += 1;
            }
        }
        Ok((matching,count))
    }

    fn document(&self, entry: &Entry) -> Result<Option<Value>>
    {
        if let Some(snapshot) = &entry.snapshot
        {
            return Ok(Some(self.project.frozen_source(snapshot)?));
        }
        let revision = identity(&entry.row["revision_id"])?;
        if self.project.state.revisions.contains_key(&revision)
        {
            return Ok(Some(self.project.read_revision(revision)?));
        }
        Ok(None)
    }

    fn select(&mut self, page: &str, kind: Kind, id: Uuid, pin: Option<Uuid>) -> Result<Value>
    {
        let entry = self.entries(kind.category(),Some((kind,id)))?.into_iter().next()
            .ok_or(Error::MissingArtifact("이 프로젝트에 선택한 기록이 없습니다."))?;
        if page == "origin"
        {
            let document = self.document(&entry)?.ok_or(Error::MissingArtifact("기록의 원래 설계 개정이 보존되지 않았습니다."))?;
            let raw = canonical_bytes(&document)?;
            return Ok(json!({"row":entry.row,"snapshot":entry.snapshot,"sha256":canonical_hash(&document)?,
                "metadata":document["metadata"],"bytes":raw.len(),"document":(raw.len() <= MAX_ORIGIN).then_some(&document)}));
        }
        self.record_detail(entry,pin)
    }
}

fn exact(value: &Value, fields: &[&str]) -> bool
{
    value.as_object().is_some_and(|object| object.len() == fields.len() && fields.iter().all(|key| object.contains_key(*key)))
}

fn query(input: &Value) -> Result<String>
{
    input.as_str().filter(|value| value.chars().count() <= 256).map(fold)
        .ok_or(Error::Schema("개정과 객체 검색어는 256자 이내의 문자열이어야 합니다."))
}

fn fold(text: &str) -> String
{
    text.nfkc().collect::<String>().trim().case_fold().collect()
}

fn row_order(row: &Value) -> (i64,&str,&str,&str)
{
    (row["time"].as_i64().unwrap_or_default(),row["name"].as_str().unwrap_or_default(),
        row["kind"].as_str().unwrap_or_default(),row["id"].as_str().unwrap_or_default())
}
