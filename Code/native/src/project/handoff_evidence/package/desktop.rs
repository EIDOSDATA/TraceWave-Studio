//! @brief 데스크톱에서 같은 발행 계약으로 검증 사본을 저장한다.

use super::*;
use crate::project::result_pages::export_files::publish_single;

#[cfg(test)]
mod recorded;
mod scope;

/// @brief 출력 화면에서 조회할 두 가지 발행 형식이다.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DesktopPackageKind
{
    Handoff,
    Archive,
}

impl DesktopPackageKind
{
    fn profile(self) -> &'static str
    {
        match self
        {
            Self::Handoff => HANDOFF_PROFILE,
            Self::Archive => ARCHIVE_EXPORT_PROFILE,
        }
    }
}

/// @brief 이미 같은 읽기 스트림에서 길이와 해시를 확인한 전달 사본이다.
pub struct PreparedPackageCopy
{
    file_name: String,
    raw: Vec<u8>,
    workspace: PathBuf,
}

impl PreparedPackageCopy
{
    pub(in crate::project) fn new(file_name: String, raw: Vec<u8>, workspace: PathBuf) -> Self
    {
        Self {file_name,raw,workspace}
    }

    /// @brief Windows 저장 선택기에 원래 발행의 제안 이름을 제공한다.
    pub fn file_name(&self) -> &str
    {
        &self.file_name
    }

    /// @brief 작업 영역 바깥의 새 파일로만 원래 발행 바이트를 저장한다.
    pub fn save_to(self, path: &Path) -> Result<()>
    {
        publish_single(path,&self.workspace,&self.raw)
    }
}

impl Project
{
    /// @brief 공용 미리보기와 화면에서 읽을 보고서 본문을 한 번 준비한다.
    pub fn desktop_package_review(&self, kind: DesktopPackageKind, input: &Value) -> Result<Value>
    {
        match kind
        {
            DesktopPackageKind::Handoff =>
            {
                let mut prepared = self.prepare_handoff_package(input)?;
                let markdown = prepared.members.contents.get("report.md")
                    .ok_or(Error::Integrity("검토할 인계 보고서 본문이 없습니다."))?;
                let markdown = std::str::from_utf8(markdown).map_err(|_| Error::Integrity("UTF-8 인계 보고서가 필요합니다."))?;
                prepared.preview["report_markdown"] = json!(markdown);
                Ok(prepared.preview)
            }
            DesktopPackageKind::Archive =>
            {
                if original_id(&input["expected_revision"])? != self.head()
                {
                    return Err(Error::Conflict("복원용 묶음의 기준 개정이 바뀌었습니다."));
                }
                crate::preview_project_archive(self,input["include_sources"].as_bool().unwrap_or(false))
            }
        }
    }

    /// @brief 전달 범위를 검토한 공개 편집 기록자에 발행을 접수한다.
    pub fn publish_desktop_package(&mut self, kind: DesktopPackageKind, input: &Value, review: &str, request: Uuid) -> Result<Value>
    {
        if !crate::archive::valid_digest(review) || !input.is_object()
        {
            return Err(Error::Schema("검토한 ZIP의 입력과 SHA-256이 필요합니다."));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = request.to_string();
        let mut body = input.clone();
        body["review_hash"] = json!(review);
        let method = match kind
        {
            DesktopPackageKind::Handoff => PACKAGE_BUILD,
            DesktopPackageKind::Archive => "archive.export.build",
        };
        let digest = canonical_hash(&json!({"method":method,"context":{"project_id":self.id()},"input":body}))?;
        match kind
        {
            DesktopPackageKind::Handoff => self.publish_handoff_package(epoch,&key,digest,input,review,now),
            DesktopPackageKind::Archive => self.publish_archive(ArchiveBuildRequest {
                epoch,key:&key,digest,expected:original_id(&input["expected_revision"])?,
                include_sources:input["include_sources"].as_bool().unwrap_or(false),review_hash:review,
            },now),
        }
    }

    /// @brief 선택한 형식에서 다시 열고 저장할 수 있는 이전 발행을 읽는다.
    pub fn desktop_package_list(&self, kind: DesktopPackageKind) -> Value
    {
        self.publication_list(kind.profile())
    }

    /// @brief 보존 발행의 SHA-256을 확인하고 외부 저장에 사용할 바이트를 반환한다.
    pub fn desktop_package_copy(&self, kind: DesktopPackageKind, package: Uuid, digest: &str) -> Result<PreparedPackageCopy>
    {
        let entry = self.state.publications.get(&package).filter(|entry| entry.profile == kind.profile())
            .ok_or(Error::Conflict("선택한 형식에 저장할 발행 기록이 없습니다."))?;
        let (file_name,raw) = entry.prepare_copy(self,digest)?;
        Ok(PreparedPackageCopy::new(file_name,raw,self.protected_workspace().to_owned()))
    }
}
