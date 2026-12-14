//! @brief 봉인본에 기록된 문헌과 실제 대조한 원문을 서로 다른 영역에 표시한다.

use super::*;
use crate::workspace::literature::{card_scope, source_locator};

/// @brief 지원 역할과 문구를 한 곳에 두고 실제 카드에 없으면 단추를 만들지 않는다.
pub(super) const ROLES: [(&str, &str, &str); 3] = [
    ("top_copper", "geometry-source-top", "상부 동박"),
    ("outline_reference", "geometry-source-outline", "외곽 참조"),
    ("schematic_layout", "geometry-source-layout", "회로와 배치 PDF"),
];

/// @brief 각 ZIP 역할의 경로·해시와 내부 ZIP의 해시를 별도로 제공한다.
pub(super) fn references(record: &Value) -> Div
{
    let evidence = &record["evidence"];
    div().min_w_0().flex().flex_col().gap_1()
        .child(section_title("원문 위치와 사본").text_sm().bg(rgb(0xf4f7fb)).p_2())
        .children(rows(&record["source"]["references"]).iter().enumerate().map(|(index, reference)|
        {
            label(format!("geometry-source-reference-{index}"), text(reference).to_owned())
        }))
        .children([("path", "보존 경로"), ("sha256", "원문 SHA-256"), ("locator", "원문 위치"),
            ("archive_path", "원문 묶음"), ("archive_sha256", "묶음 SHA-256"), ("inner_member", "내부 원문"),
            ("inner_sha256", "내부 원문 SHA-256")].into_iter().filter_map(|(key, title)|
        {
            let value = evidence[key].as_str()?;
            let value = if key == "locator" { source_locator(value) } else { value };
            Some(label(format!("geometry-source-{key}"), format!("{title} · {value}")))
        }))
        .children(rows(&evidence["members"]).iter().enumerate().map(|(i, member)|
        {
            div().min_w_0().border_l_2().border_color(rgb(0xd5deea)).pl_2()
                .child(label(format!("geometry-source-path-{i}"), text(&member["path"]).to_owned()))
                .child(label(format!("geometry-source-sha-{i}"), format!("SHA-256 {}", text(&member["sha256"]))))
        }))
        .child(label("geometry-source-original-digest", format!("보존 사본 SHA-256 {}", text(&record["source_hash"]))))
        .child(label("geometry-source-record-digest", format!("채택 기록 SHA-256 {}", text(&record["record_hash"]))))
        .when_some(record["source"]["scope"].as_str(), |panel, scope|
        {
            panel.child(label("geometry-source-scope", card_scope(scope).to_owned()))
        })
        .children(rows(&evidence["source_reported"]).iter().enumerate().map(|(index, item)|
        {
            label(format!("geometry-source-observation-{index}"), format!("원문 · {}", text(item)))
        }))
}

impl SourceView
{
    /// @brief 파일을 선택하는 것만으로 외부 프로그램을 실행하지 않는다.
    pub(super) fn choose_button(&self, evidence: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let (id, title, role) = if evidence["archive_sha256"].is_string()
        {
            let Some((role, _, _)) = ROLES.into_iter().find(|(role, _, _)|
                rows(&evidence["members"]).iter().any(|file| file["role"].as_str() == Some(*role))) else
            {
                return div();
            };
            let role = self.reader.original().map_or(role, |(_, current)| current);
            ("geometry-source-open-zip", "원문 ZIP 선택 및 대조", role)
        }
        else if evidence["path"].as_str().is_some_and(|path| path.to_ascii_lowercase().ends_with(".pdf"))
            && evidence["sha256"].is_string()
        {
            ("geometry-source-open-pdf", "원문 PDF 선택 및 대조", "pdf")
        }
        else
        {
            return div();
        };
        self.pdf_focus.track(self.frame.bind(control(id, title, 49), cx, move |workspace, window, cx|
        {
            workspace.choose_source_file(role, window, cx);
        }))
    }
}
