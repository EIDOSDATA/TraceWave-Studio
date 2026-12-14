//! @brief 대조한 문헌 한 건을 보존하고 오류 후 이전 원본 재확인과 명시적인 PDF 열기를 처리한다.

use super::*;

mod feedback;
mod gerber;
mod panel;
mod position;

use feedback::Failure;

#[cfg(test)]
mod tests;

struct Document
{
    role: &'static str,
    path: PathBuf,
    review: Value,
    saved: Option<PathBuf>,
    first: usize,
}

pub(super) struct Reader
{
    current: Option<Document>,
    failure: Option<Failure>,
    retry: FocusTarget,
    recover: FocusTarget,
    pub(super) focus: FocusTarget,
}

impl Reader
{
    /// @brief 대조 경로와 저장 위치는 이 창의 수명에만 연결한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self {
            current: None, failure: None, focus: FocusTarget::new(57, window, cx),
            retry: FocusTarget::new(58, window, cx), recover: FocusTarget::new(58, window, cx),
        }
    }

    /// @brief 열어 본 원문이 있으면 저장이나 대조 안내를 해당 제목 아래에 고정한다.
    pub(super) fn has_document(&self) -> bool
    {
        self.current.is_some()
    }

    /// @brief 교체 실패 뒤에도 마지막으로 일치했던 원문의 위치와 종류만 다시 조회할 수 있다.
    pub(super) fn original(&self) -> Option<(PathBuf, &'static str)>
    {
        self.current.as_ref().map(|file| (file.path.clone(), file.role))
    }

    /// @brief ZIP 사본의 이름은 봉인한 내부 파일의 이름에서만 가져온다.
    pub(super) fn save_name(&self) -> Option<&str>
    {
        let file = self.current.as_ref().filter(|file| self.failure.is_none() && file.role != "pdf")?;
        file.review["file_name"].as_str()
    }
}

impl SourceView
{
    /// @brief 새 조회 결과가 정상일 때만 현재 원문을 교체한다.
    pub(super) fn load_source(
        &mut self, project: &Project, geometry: Uuid, path: PathBuf, role: &'static str,
        window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        self.frame = Frame::new();
        match project.review_desktop_geometry_source(self.revision, geometry, &path, role)
        {
            Ok(review) =>
            {
                self.reader.current = Some(Document::checked(self.reader.current.as_ref(), path, role, review));
                self.reader.failure = None;
                self.notice = None;
                self.reader.focus.focus(window, cx);
            }
            Err(error) =>
            {
                self.reader.failure = self.reader.current.as_mut().map(|previous|
                {
                    previous.saved = None;
                    Failure::Source
                });
                self.notice = Some((error.to_string(), true));
                self.pdf_focus.focus(window, cx);
            }
        }
    }
}

impl Workspace
{
    /// @brief 사용자가 PDF 열기 단추를 직접 실행한 경우에만 선택 또는 저장한 파일을 재확인한다.
    fn open_checked_pdf(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let Some(view) = editor.source.as_mut().filter(|view| view.page == Page::Values
            && view.reader.failure.is_none() && view.picking.is_none()) else
        {
            return;
        };
        let Some(file) = &mut view.reader.current else
        {
            return;
        };
        let checked = match (file.role, file.saved.as_deref())
        {
            ("pdf", _) => self.project.verify_desktop_geometry_source_pdf(view.revision, editor.geometry, &file.path),
            ("schematic_layout", Some(path)) =>
                self.project.verify_desktop_geometry_member_pdf(view.revision, editor.geometry, path),
            _ => return,
        };
        view.frame = Frame::new();
        view.notice = Some(match checked
        {
            Ok(path) =>
            {
                view.reader.focus.focus(window, cx);
                cx.open_with_system(&path);
                ("원문을 다시 대조하고 PDF 열기를 요청했습니다.".to_owned(), false)
            }
            Err(error) =>
            {
                view.reader.failure = Some(if file.saved.take().is_some()
                {
                    Failure::SavedPdf
                }
                else
                {
                    Failure::Source
                });
                view.reader.recover.focus(window, cx);
                (error.to_string(), true)
            }
        });
        cx.notify();
    }
}
