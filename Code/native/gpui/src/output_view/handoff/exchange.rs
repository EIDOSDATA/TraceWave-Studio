//! @brief 이름이 같은 교환 파일도 완료 작업, 원 발행 및 매니페스트로 구분한다.

use super::*;

/// @brief 검수 보고서를 원래 발행 파일로 오인하지 않도록 두 작업의 출처만 따로 저장한다.
pub(super) struct Exchange
{
    pub(super) index: usize,
    job: String,
    original: Option<String>,
    format: String,
    file: String,
    bytes: u64,
    digest: String,
    manifest: String,
    status: String,
}

/// @brief 명세에 기록된 주 산출물만 찾는다. 검수·부속 자료를 대체 파일로 삼지 않는다.
fn primary(artifacts: &Value) -> Option<&Value>
{
    rows(artifacts).iter().find(|file|
    {
        matches!(file["role"].as_str(), Some("drawing" | "step" | "pcb_geometry" | "job"))
    })
}

/// @brief 화면에는 프로젝트 경로를 붙이지 않고 기록에 있는 파일명만 표시한다.
fn file_name(file: &Value) -> Option<&str>
{
    file["uri"].as_str()?.rsplit('/').next().filter(|name| !name.trim().is_empty())
}

/// @brief 재검수는 원 발행과 동일한 스냅샷·프로필·매니페스트를 모두 확인해야 한다.
pub(super) fn describe(index: usize, row: &Value, source: &Value, task: &Value, origin: &Value) -> Result<Exchange>
{
    let result = &task["result"];
    let original = &origin["result"];
    let recheck = row["name"] == "export.verify";
    if row["kind"] != "output" || row["id"] != task["job_id"] || row["name"] != task["operation_method"]
        || row["listed_in_revision"] != source["revision_id"] || task["state"] != "completed"
        || origin["state"] != "completed" || origin["operation_method"] != "export.build"
        || origin["profile"] != task["profile"] || !task["profile"].is_string()
        || source["project_id"] != task["project_id"] || task["project_id"] != origin["project_id"]
        || !same_snapshot(source, &result["snapshot"]) || result["snapshot"] != original["snapshot"]
        || row["detail"]["artifacts"] != result["artifacts"]
    {
        return Err(Error::Integrity("선택한 교환 근거와 원 발행의 작업 또는 봉인 원본이 다릅니다."));
    }
    let manifest = origin["manifest_sha256"].as_str().filter(|value| digest(value))
        .ok_or(Error::Integrity("원 발행의 매니페스트 해시가 없습니다."))?;
    if !rows(&original["artifacts"]).iter().any(|file| file["role"] == "manifest" && file["sha256"] == manifest)
        || (recheck && (result["original_job_id"] != origin["job_id"] || result["source_manifest_sha256"] != manifest))
        || (!recheck && (task["job_id"] != origin["job_id"] || row["detail"]["format"] != origin["format"]))
    {
        return Err(Error::Integrity("검수 보고서가 가리키는 원 발행 또는 매니페스트가 다릅니다."));
    }
    let file = primary(&original["artifacts"]).ok_or(Error::Integrity("원 발행의 주 교환 파일이 없습니다."))?;
    let name = file_name(file).ok_or(Error::Integrity("교환 파일의 이름이 없습니다."))?;
    let sha = file["sha256"].as_str().filter(|value| digest(value))
        .ok_or(Error::Integrity("교환 파일의 SHA-256이 없습니다."))?;
    let bytes = file["bytes"].as_u64().filter(|value| *value > 0)
        .ok_or(Error::Integrity("교환 파일의 크기가 없습니다."))?;
    let status = match result["status"].as_str()
    {
        Some("generated_unverified") => "생성 · 미검수",
        Some("passed_profile") => "해당 형식의 검수 통과",
        _ => text_value(&result["status"]),
    };
    Ok(Exchange
    {
        index,
        job: text_value(&task["job_id"]).to_owned(),
        original: recheck.then(|| text_value(&origin["job_id"]).to_owned()),
        format: text_value(&origin["format"]).to_ascii_uppercase(),
        file: name.to_owned(),
        bytes,
        digest: sha.to_owned(),
        manifest: manifest.to_owned(),
        status: status.to_owned(),
    })
}

/// @brief 목록에서는 작게 보이는 이름에도 서로 다른 완료 작업의 식별자를 덧붙인다.
pub(super) fn name(row: &Value) -> String
{
    if row["kind"] != "output"
    {
        return text_value(&row["name"]).to_owned();
    }
    let id = text_value(&row["id"]);
    let short = id.split('-').next().unwrap_or(id);
    match row["name"].as_str()
    {
        Some("export.build") =>
        {
            let format = text_value(&row["detail"]["format"]).to_ascii_uppercase();
            let file = primary(&row["detail"]["artifacts"]).and_then(file_name).unwrap_or("파일명 미기록");
            format!("{format} 발행 · {file} · {short}")
        }
        Some("export.verify") => format!("교환 재검수 · {short}"),
        Some("geometry.build") => format!("형상 생성 · {short}"),
        _ => format!("{} · {short}", text_value(&row["name"])),
    }
}

impl Exchange
{
    /// @brief 명시한 작업만 읽어 대조하며 다른 발행 파일로 대체하거나 재검수를 실행하지 않는다.
    pub(super) fn load(project: &Project, index: usize, row: &Value, source: &Value) -> Result<Self>
    {
        let id = uuid(&row["id"])?;
        let task = project.export_get(id)?;
        if row["name"] == "export.verify"
        {
            let origin = project.export_get(uuid(&task["result"]["original_job_id"])?)?;
            describe(index, row, source, &task, &origin)
        }
        else
        {
            describe(index, row, source, &task, &task)
        }
    }

    /// @brief 대조 결과와 근거 사본의 범위를 다르게 알리고 닫으면 원래 행으로 돌아간다.
    pub(super) fn render(&self, form: &HandoffView, cx: &mut Context<Workspace>) -> Div
    {
        let index = self.index;
        let method = if self.original.is_some()
        {
            "재검수"
        }
        else
        {
            "발행"
        };
        let title = format!("{} {method} · {}", self.format, self.file);
        let group = group("handoff-evidence-inspector", title.clone()).child(section_title(title).text_sm())
            .child(label("handoff-exchange-job", format!("작업 {}", self.job)))
            .when_some(self.original.as_ref(), |panel, original| panel
                .child(label("handoff-exchange-original", format!("원 발행 {original}")))
                .child(label("handoff-exchange-copy-scope",
                    "재검수 사본은 검수 자료만 포함합니다. 원본 파일은 발행 행에서 따로 선택하십시오.".to_owned())))
            .child(label("handoff-exchange-file", format!("원본 {} · {}바이트", self.file, self.bytes)))
            .child(label("handoff-exchange-sha", format!("기록된 파일 SHA-256 {}", self.digest)))
            .child(label("handoff-exchange-manifest", format!("원 매니페스트 SHA-256 {}", self.manifest)))
            .child(label("handoff-exchange-status", format!("기록 상태 {} · 제작 적합성 미확립", self.status)))
            .child(command(control("handoff-exchange-close", "근거 행으로 돌아가기", 151), cx, move |view, _, _|
            {
                view.handoff.inspected = None;
                Ok(Some(view.handoff.focus.detail[index].handle()))
            }));
        form.focus.inspector.track(group)
    }
}
