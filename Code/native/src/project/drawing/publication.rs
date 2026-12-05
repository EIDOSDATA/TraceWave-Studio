//! @brief 검토한 기술 도면과 출처를 원자적으로 게시하고 중단 뒤 같은 요청을 확인한다.

use super::*;
use std::io::ErrorKind;

pub(super) const FILE_LIMIT: u64 = 16*1024*1024;
pub(super) const PACKAGE_LIMIT: u64 = 64*1024*1024;
pub(super) const MANIFEST_SCHEMA: &str = "rfad.exchange-package/0.1";
pub(super) const JSON: &str = "application/json";

pub(super) struct DrawingFile
{
    name: String,
    role: &'static str,
    media_type: &'static str,
    pub(super) raw: Vec<u8>,
}

impl DrawingFile
{
    fn record(&self) -> Value
    {
        json!({"path":self.name,"role":self.role,"media_type":self.media_type,"bytes":self.raw.len(),"sha256":sha256(&self.raw)})
    }

    pub(super) fn artifact(&self, parent: &str, run: Uuid, snapshot: &Value, format: DrawingFormat) -> Value
    {
        json!({"artifact_id":Uuid::new_v5(&run,self.name.as_bytes()),"uri":format!("{parent}/{}",self.name),
            "role":self.role,"media_type":self.media_type,"bytes":self.raw.len(),"sha256":sha256(&self.raw),
            "run_id":run,"snapshot_id":snapshot["snapshot_id"],"producer":format.producer(),"profile_id":DRAWING_PROFILE,
            "status":"generated_unverified"})
    }
}

impl Project
{
    /// @brief 공개 발행 요청이 검토한 스냅샷, 종이 벡터와 네이티브 제작기에 연결되는지 확인한다.
    pub(crate) fn admit_drawing_build(&self, input: &Value) -> Result<Value>
    {
        self.checked_drawing_build(input).map(|(review,_)| review)
    }

    fn checked_drawing_build(&self, input: &Value) -> Result<(Value,Option<pdf_font::Font>)>
    {
        if DrawingFormat::parse(&input["format"]).is_none()
        {
            return Err(Error::Unsupported("현재 네이티브 기술 도면 발행은 SVG, DXF와 PDF를 지원합니다."));
        }
        let (preview,font) = self.drawing_review(input)?;
        if input["format"] == "pdf" && preview["can_build"] != true && !preview["pages"].as_array().is_none_or(Vec::is_empty)
        {
            return Err(Error::Unsupported("PDF 도면을 발행하려면 원문 글리프와 임베딩을 지원하는 TrueType 글꼴이 필요합니다."));
        }
        if preview["can_build"] != true || preview["review_hash"] != input["review_hash"]
        {
            return Err(Error::Conflict("도면의 검토한 원본, 옵션 또는 네이티브 발행 환경이 다릅니다."));
        }
        Ok((preview,font))
    }

    /// @brief 동일한 검토 벡터로 파일을 쓰고 기존 폴더와 충돌하면 바이트가 같은 접수만 복구한다.
    pub(in crate::project) fn publish_drawing(&self, run: Uuid, input: &Value) -> Result<Value>
    {
        let (preview,font) = self.checked_drawing_build(input)?;
        let format = DrawingFormat::parse(&input["format"]).ok_or(Error::Integrity("검토한 도면 발행 형식이 없습니다."))?;
        let snapshot = &preview["snapshot"];
        let document = self.frozen_source(snapshot)?;
        let pages = rows(&preview["pages"])?;
        let file_count = format.file_count(pages);
        let mut files = Vec::with_capacity(file_count+3);
        let mut readers = Vec::with_capacity(file_count);
        for index in 0..file_count
        {
            let raw = format.write(pages,index,font.as_ref())?;
            if raw.len() as u64 > FILE_LIMIT
            {
                return Err(Error::Resource("기술 도면 한 쪽의 최대 파일 크기는 16 MiB입니다."));
            }
            readers.push(format.read(&raw,pages,index,&preview["font"])?);
            files.push(DrawingFile {name:format.page_file(index),role:"drawing",media_type:format.media(),raw});
        }
        let (opening,limits) = match format
        {
            DrawingFormat::Svg => ("XML 재열기",json!({"svg_font_embedded":false,"manufacturing_tolerance":null})),
            DrawingFormat::Dxf => ("DXF 엔티티·구멍 재열기",json!({"dxf_font_embedded":false,"manufacturing_tolerance":null})),
            DrawingFormat::Pdf => ("PDF 종이·글꼴·구멍 재열기",json!({"pdf_font_embedded":true,"font":preview["font"],
                "pdf_arc_encoding":"cubic_bezier_maximum_15_deg","manufacturing_tolerance":null})),
        };
        let mut verification = json!({"schema":"rfad.exchange-verification/0.1","status":"passed_profile","profile":DRAWING_PROFILE,
            "checks":[opening,"실제 밀리미터 용지와 해석형 외곽","치수와 원래 객체 연결"],
            "reader":{"formats":readers,"separate_writer_and_reader_paths":true},
            "kernel_independent":false,"manufacturing_verified":false,"physics_verified":false,"recipient_application_verified":false,
            "limits":limits});
        if let Some(review) = preview.get("annotation_review")
        {
            verification["annotation_review"] = review.clone();
        }
        files.push(json_file("validation.json","verification",&verification)?);
        let mut records: Vec<_> = files.iter().map(DrawingFile::record).collect();
        let mut frozen_input = json!({"snapshot":snapshot,"profile":DRAWING_PROFILE,"format":format.name(),"options":input["options"],
            "source_hash":snapshot["content_hash"],"pages":pages,"producer":format.producer(),"review_hash":preview["review_hash"]});
        if format == DrawingFormat::Pdf
        {
            frozen_input["font"] = preview["font"].clone();
        }
        let sidecar = json!({"schema":"rfad.exchange-sidecar/0.1","snapshot":snapshot,"profile":DRAWING_PROFILE,"run_id":run,
            "input_sha256":canonical_hash(&frozen_input)?,"format":format.name(),"options":input["options"],"source_semantics":document,
            "source_bindings":source_bindings(&document,pages)?,"files":records,"verification":verification,"native_input":frozen_input});
        let record = json_file("sidecar.json","source",&sidecar)?;
        records.push(record.record());
        files.push(record);
        let manifest = json!({"schema":MANIFEST_SCHEMA,"profile":DRAWING_PROFILE,"source_snapshot":snapshot,"run_id":run,
            "status":"generated_unverified","format":format.name(),"files":records,"verification":verification});
        files.push(json_file("manifest.json","manifest",&manifest)?);
        let total = files.iter().map(|file| file.raw.len() as u64).sum::<u64>();
        if total > PACKAGE_LIMIT
        {
            return Err(Error::Resource("기술 도면의 전체 패키지는 최대 64 MiB입니다."));
        }
        let artifact_folder = format!("{}/artifacts",self.api_path()?);
        let parent = self.owned_subfolder(&artifact_folder)?;
        let target = parent.join(run.to_string());
        match fs::symlink_metadata(&target)
        {
            Ok(_) => (),
            Err(error) if error.kind() == ErrorKind::NotFound =>
            {
                let temporary = tempfile::Builder::new().prefix(".tracewave-drawing-").tempdir_in(&parent)?;
                let staged = temporary.path().join("publish");
                fs::create_dir(&staged)?;
                for file in &files
                {
                    write_immutable(&staged.join(&file.name),&file.raw)?;
                }
                crate::archive::publish_project_folder(&staged,&target)?;
            }
            Err(error) => return Err(error.into()),
        }
        let committed = format!("{artifact_folder}/{run}");
        verify_published_files(self,&target,&committed,&files,pages,format,&preview["font"])?;
        let artifacts: Vec<_> = files.iter().map(|file| file.artifact(&committed,run,snapshot,format)).collect();
        Ok(json!({"snapshot":snapshot,"profile":DRAWING_PROFILE,"format":format.name(),"status":"generated_unverified",
            "verification":verification,"artifacts":artifacts,"prepared_artifacts":artifacts,"kernel_independent":false,
            "manufacturing_verified":false,"physics_verified":false}))
    }
}

pub(super) fn json_file(name: &str, role: &'static str, value: &Value) -> Result<DrawingFile>
{
    let raw = canonical_bytes(value)?;
    if raw.len() as u64 > FILE_LIMIT
    {
        return Err(Error::Resource("도면 패키지의 원문은 파일당 최대 16 MiB입니다."));
    }
    Ok(DrawingFile {name:name.to_owned(),role,media_type:JSON,raw})
}

fn source_bindings(document: &Value, pages: &[Value]) -> Result<Value>
{
    let scene = super::super::canvas_scene::canvas_scene(document)?;
    let mut names = rows(&scene["shapes"])?.iter().filter_map(|shape| {
        Some((shape["id"].as_str()?.to_owned(),shape["label"].clone()))
    }).collect::<serde_json::Map<_,_>>();
    for original in mechanical::sources(document)
    {
        let id = original["id"].as_str().ok_or(Error::Integrity("도면의 제조 원본 식별자가 없습니다."))?;
        names.insert(id.to_owned(),original["name"].clone());
    }
    for original in document["extensions"]["rfad.physical_setup"]["surfaces"].as_array().into_iter().flatten()
    {
        let id = original["id"].as_str().ok_or(Error::Integrity("도면의 표면층 원본 식별자가 없습니다."))?;
        names.insert(id.to_owned(),original["name"].clone());
    }
    let annotated = pages.iter().any(|page| page.get("annotation_review").is_some());
    let annotation_sources = std::iter::once(&document["board"])
        .chain(document["ports"].as_array().into_iter().flatten())
        .chain(document["extensions"]["rfad.smart-dimensions"]["items"].as_array().into_iter().flatten());
    if annotated
    {
        for source in annotation_sources.clone()
        {
            if let Some(id) = source["id"].as_str()
                && let Some(name) = source["name"].as_str().or_else(|| scene["board"]["label"].as_str().filter(|_| source["id"] == document["board"]["id"]))
            {
                names.insert(id.to_owned(),json!(name));
            }
        }
    }
    let mut dimensions = BTreeMap::<String,Vec<Value>>::new();
    let mut seen = BTreeSet::new();
    for page in pages
    {
        for shape in rows(&page["primitives"])?.iter().filter(|row| row["role"] == "geometry" && row["source_id"] == row["layer_id"])
        {
            if let Some(id) = shape["source_id"].as_str()
                && let Some(layer) = rows(&document["stackup"])?.iter().find(|layer| layer["id"] == id)
            {
                names.insert(id.to_owned(),layer["name"].clone());
            }
        }
        for view in rows(&page["viewports"])?
        {
            for row in rows(&view["dimensions"])?
            {
                let key = (row["source_id"].as_str().unwrap_or_default(),row["dimension_key"].as_str().unwrap_or_default());
                if seen.insert((key.0.to_owned(),key.1.to_owned()))
                {
                    dimensions.entry(key.0.to_owned()).or_default().push(row.clone());
                }
            }
        }
    }
    let dimensions = rows(&document["geometry"])?.iter().chain(mechanical::sources(document))
        .chain(annotation_sources.filter(|_| annotated)).filter_map(|row| {
        let entity = row["id"].as_str()?;
        let items = dimensions.remove(entity)?;
        Some(json!({"entity_id":entity,"label":names[entity],"items":items}))
    }).collect::<Vec<_>>();
    Ok(json!({"names":names,"dimensions":dimensions}))
}

fn verify_published_files(project: &Project, folder: &Path, relative: &str, files: &[DrawingFile], pages: &[Value],
    format: DrawingFormat, font: &Value) -> Result<()>
{
    if !fs::symlink_metadata(folder)?.file_type().is_dir() || folder.canonicalize()? != folder
    {
        return Err(Error::Integrity("게시된 도면의 폴더가 프로젝트의 일반 저장 위치와 다릅니다."));
    }
    if fs::read_dir(folder)?.collect::<std::io::Result<Vec<_>>>()?.len() != files.len()
    {
        return Err(Error::Integrity("게시한 도면의 파일 수가 검토한 목록과 다릅니다."));
    }
    for (index,file) in files.iter().enumerate()
    {
        let path = folder.join(&file.name);
        if !fs::symlink_metadata(&path)?.file_type().is_file()
        {
            return Err(Error::Integrity("게시한 도면의 일부 파일이 일반 파일이 아닙니다."));
        }
        let reference = json!({"uri":format!("{relative}/{}",file.name),"sha256":sha256(&file.raw),"bytes":file.raw.len()});
        let raw = project.read_artifact_reference(&reference,FILE_LIMIT)?;
        if index < format.file_count(pages)
        {
            format.read(&raw,pages,index,font)?;
        }
    }
    Ok(())
}
