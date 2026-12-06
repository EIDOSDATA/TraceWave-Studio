//! @brief 기존 목표 평가의 당시 입력과 봉인 표본을 읽는다.

use super::*;

const SCHEMA: &str = "rfad.target-assessment/0.1";
const ARTIFACT_LIMIT: u64 = 8 * 1024 * 1024;
const TARGET_LIMIT: usize = 64 * 1024;
const POINT_PREVIEW: usize = 8;
const ORIGINAL_PAGE_CHARS: usize = 2048;

enum AssessmentRead
{
    View(TargetAssessmentQuery),
    Original { offset: usize },
}

pub enum TargetAssessmentQuery
{
    Summary,
    Points {criterion: usize, offset: usize, limit: usize},
}

impl Project
{
    /// @brief 화면에서 선택한 복소 자료와 현재 개정의 평가 대상 및 포트를 고정한다.
    pub fn network_assessment_form(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        if source["kind"] != "network"
        {
            return Err(Error::Unsupported("현재 개정에 등록된 복소 자료를 선택하십시오."));
        }
        let selected = self.pinned_source(source,pin)?;
        let current = self.read_revision(self.head())?;
        let records = current["extensions"][crate::project::NETWORK_LIBRARY]["datasets"].as_array()
            .ok_or(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."))?;
        let entry = records.iter().find(|entry| entry["id"] == source["dataset_id"])
            .ok_or(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."))?;
        if entry["dataset"] != selected.artifact
        {
            return Err(Error::Conflict("현재 개정의 복소 자료와 선택한 원문이 다릅니다."));
        }
        let targets = current["targets"].as_array().into_iter().flatten().map(|target| {
            json!({"id":target["id"],"name":target["name"],"revision_id":target["revision_id"],"port_id":target["port_id"],
                "reference_plane":target["reference_plane"],"reference_impedance":target["reference_impedance"]})
        }).collect::<Vec<_>>();
        let descriptor = NetworkPage::decode(&selected.dataset)?.descriptor(&selected.dataset);
        bounded_result(json!({"expected_revision":self.head(),"dataset_id":entry["id"],"name":entry["name"],
            "descriptor":descriptor,"targets":targets}))
    }

    /// @brief 현재 개정에 등록된 기존 평가를 공개 네트워크 경로에서 읽는다.
    pub(crate) fn read_target_assessment(&self, expected: Uuid, id: Uuid, query: TargetAssessmentQuery) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 설계 개정이 바뀌었습니다. 자료를 다시 조회하십시오."));
        }
        let current = self.read_revision(expected)?;
        let entries = &current["extensions"][crate::project::NETWORK_LIBRARY]["assessments"];
        let entry = entry(entries.as_array().into_iter().flatten(), id)?;
        self.target_assessment(entry, &current, None, AssessmentRead::View(query))
    }

    /// @brief 선택한 복소 원본과 평가의 당시 자료를 함께 검증하고 사용자가 고른 부분을 반환한다.
    pub fn read_pinned_target_assessment(&self, source: &Value, pin: &Value, id: Uuid, query: TargetAssessmentQuery) -> Result<Value>
    {
        let source = self.pinned_source(source, pin)?;
        let entry = entry(source.assessments.iter(), id)?;
        let current = self.read_revision(self.head())?;
        self.target_assessment(entry, &current, Some(&source), AssessmentRead::View(query))
    }

    /// @brief GPUI에서 고정 원본과 평가의 해시를 검사한 뒤 당시 목표 JSON의 한 페이지를 읽는다.
    pub fn read_desktop_target_original(&self, source: &Value, pin: &Value, id: Uuid, offset: usize) -> Result<Value>
    {
        let source = self.pinned_source(source, pin)?;
        let entry = entry(source.assessments.iter(), id)?;
        let current = self.read_revision(self.head())?;
        self.target_assessment(entry, &current, Some(&source), AssessmentRead::Original {offset})
    }

    fn target_assessment(&self, entry: &Value, current: &Value, source: Option<&ResultSource>, query: AssessmentRead) -> Result<Value>
    {
        let artifact = &entry["artifact"];
        let prefix = format!("{}/", self.api_path()?);
        if artifact["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
        {
            return Err(Error::Integrity("목표 평가 원문이 현재 프로젝트 저장 영역에 속하지 않습니다."));
        }
        let bytes = self.read_artifact_reference(artifact, ARTIFACT_LIMIT).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound => Error::MissingArtifact("봉인한 목표 평가 원문이 없습니다."),
            error => error,
        })?;
        let mut report = crate::protocol::unique_json(&bytes).map_err(|_| Error::Integrity("봉인된 목표 평가를 읽을 수 없습니다."))?;
        if canonical_bytes(&report)? != bytes || report["schema"] != SCHEMA || report["target_id"] != entry["target_id"]
            || report["target_revision_id"] != entry["target_revision_id"] || report["status"] != entry["status"]
        {
            return Err(Error::Integrity("목표 평가 원문과 현재 색인이 일치하지 않습니다."));
        }
        let target = &report["evidence"]["target_original"];
        if target["id"] != entry["target_id"] || target["revision_id"] != entry["target_revision_id"]
            || report["evidence"]["project_revision"] != entry["created_revision"]
            || report["target_hash"] != canonical_hash(target)?
        {
            return Err(Error::Integrity("봉인된 평가의 당시 목표와 고정 해시가 다릅니다."));
        }
        if let Some(source) = source
        {
            if report["dataset_hash"] != canonical_hash(&source.dataset)? || report["evidence"]["dataset"] != source.artifact
            {
                return Err(Error::Integrity("목표 평가와 선택한 복소 원본의 고정 참조가 다릅니다."));
            }
        }
        let output = match query
        {
            AssessmentRead::View(TargetAssessmentQuery::Summary) =>
            {
                let revision = current["targets"].as_array().into_iter().flatten()
                    .find(|target| target["id"] == entry["target_id"]).map(|target| &target["revision_id"]);
                let changed = revision != Some(&entry["target_revision_id"]);
                summarize(&mut report)?;
                json!({"profile":crate::project::NETWORK_IMPORT_PROFILE,"entry":entry,"assessment":report,
                    "current_target_revision":revision,"target_changed":changed})
            }
            AssessmentRead::View(TargetAssessmentQuery::Points {criterion, offset, limit}) =>
            {
                let criteria = report["criteria"].as_array().ok_or(Error::Integrity("봉인한 평가의 기준 목록이 없습니다."))?;
                let selected = criteria.get(criterion).ok_or(Error::Schema("평가 기준의 위치가 범위를 벗어났습니다."))?;
                let points = selected["points"].as_array().ok_or(Error::Integrity("봉인한 평가의 실제 표본 목록이 없습니다."))?;
                if offset > points.len() || !(1..=201).contains(&limit)
                {
                    return Err(Error::Schema("평가 표본 조회는 유효한 시작 위치와 1~201개 크기가 필요합니다."));
                }
                let end = (offset + limit).min(points.len());
                json!({"profile":crate::project::NETWORK_IMPORT_PROFILE,"points":&points[offset..end],
                    "offset":offset,"total":points.len(),"next_offset":(end < points.len()).then_some(end)})
            }
            AssessmentRead::Original {offset} =>
            {
                let content = serde_json::to_string_pretty(target)?;
                let total = content.chars().count();
                if offset >= total
                {
                    return Err(Error::Schema("당시 목표 원문의 시작 위치가 범위를 벗어났습니다."));
                }
                let page: String = content.chars().skip(offset).take(ORIGINAL_PAGE_CHARS).collect();
                let end = offset + page.chars().count();
                json!({"target_revision_id":target["revision_id"],"sha256":report["target_hash"],"text":page,
                    "offset":offset,"end":end,"total":total,
                    "previous_offset":(offset > 0).then_some(offset.saturating_sub(ORIGINAL_PAGE_CHARS)),
                    "next_offset":(end < total).then_some(end)})
            }
        };
        bounded_result(output)
    }
}

fn entry<'a>(entries: impl Iterator<Item = &'a Value>, id: Uuid) -> Result<&'a Value>
{
    let id = json!(id);
    let mut entries = entries.filter(|entry| entry["id"] == id);
    let entry = entries.next().ok_or(Error::Conflict("선택한 개정에 해당 목표 평가가 없습니다."))?;
    if entries.next().is_some()
    {
        return Err(Error::Integrity("같은 목표 평가가 개정 색인에 중복되었습니다."));
    }
    Ok(entry)
}

pub(in crate::project) fn summarize(report: &mut Value) -> Result<()>
{
    let mut bounds: Option<[f64; 2]> = None;
    let criteria = report["criteria"].as_array_mut().ok_or(Error::Integrity("봉인한 평가의 기준 목록이 없습니다."))?;
    for criterion in criteria
    {
        let criterion = criterion.as_object_mut().ok_or(Error::Integrity("봉인한 평가 기준의 구조가 다릅니다."))?;
        let points = criterion.remove("points").ok_or(Error::Integrity("봉인한 평가의 실제 표본 목록이 없습니다."))?;
        let points = points.as_array().ok_or(Error::Integrity("봉인한 평가의 실제 표본 목록이 없습니다."))?;
        for point in points
        {
            let hz = point["frequency_hz"].as_f64().ok_or(Error::Integrity("봉인한 평가의 주파수가 다릅니다."))?;
            bounds = Some(bounds.map_or([hz,hz],|[low,high]| [low.min(hz),high.max(hz)]));
        }
        criterion.insert("point_count".to_owned(),json!(points.len()));
        criterion.insert("points_preview".to_owned(),json!(&points[..points.len().min(POINT_PREVIEW)]));
        criterion.insert("points_preview_limit".to_owned(),json!(POINT_PREVIEW));
        criterion.insert("all_points_method".to_owned(),json!("network.assessment.points"));
    }
    let [low, high] = bounds.map_or([None,None],|values| values.map(Some));
    report["frequency_min_hz"] = json!(low);
    report["frequency_max_hz"] = json!(high);
    let target = &report["evidence"]["target_original"];
    let length = canonical_bytes(target)?.len();
    if length > TARGET_LIMIT
    {
        report["evidence"]["target_original_summary"] = json!({"id":target["id"],"revision_id":target["revision_id"],
            "name":target["name"],"sha256":canonical_hash(target)?,"bytes":length,"full_original_in":"assessment_artifact"});
        report["evidence"].as_object_mut().ok_or(Error::Integrity("목표 평가의 원문 근거가 다릅니다."))?.remove("target_original");
    }
    Ok(())
}
