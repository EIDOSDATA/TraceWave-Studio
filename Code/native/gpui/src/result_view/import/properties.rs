//! @brief 가져오기 속성은 왼쪽의 기존 결과와 분리해 새 자료의 실제 조건만 보여 준다.

use super::{ImportFormat, ImportView, Project, ReviewState, array, section_title, status};
use gpui::{Div, Role, div, prelude::*, rgb};

impl ImportView
{
    /// @brief 결과가 없는 프로젝트와 측정 기록으로 넘긴 초안에도 보존·저장 경계를 명시한다.
    pub(in crate::result_view) fn properties(&self, project: &Project, recording: bool) -> Div
    {
        let mut provenance = div().id("import-provenance").accessibility_id("import-provenance")
            .role(Role::Group).aria_label("가져올 측정 자료의 출처와 등록 상태")
            .min_w_0().flex().flex_col().gap_2().p_3().text_sm().text_color(rgb(0x20344c))
            .child(section_title("측정 자료").text_sm());
        if recording
        {
            provenance = provenance.child(status("import-record-pending",
                "시료와 교정 기록을 함께 검토 중입니다. 기록 편집에서 원본을 확인하세요.".to_owned()));
        }
        else if self.state(project) == ReviewState::Registered
        {
            if let Some(source) = &self.registered
            {
                let revision = source["revision_id"].as_str().unwrap_or("미정");
                let dataset = source["dataset_id"].as_str().unwrap_or("미정");
                provenance = provenance.child(status("import-registered-revision", format!("등록 개정 {revision}")))
                    .child(status("import-registered-dataset", format!("등록 자료 {dataset}")));
            }
        }
        else if self.csv_editor.is_some() || self.draft.is_none()
        {
            if let Some(file) = &self.csv_file
            {
                provenance = provenance.child(status("import-selected-name", format!("CSV · {}", file.name())))
                    .child(status("import-pending-mapping", "열 대응을 검토한 뒤 포트 조건을 표시합니다.".to_owned()));
            }
            else
            {
                provenance = provenance.child(status("import-formats", "Touchstone · CSV · 정규 HDF5".to_owned()))
                    .child(status("import-csv-hint", "CSV는 열 대응 파일 또는 직접 입력이 필요합니다.".to_owned()));
            }
        }
        else if let Some(draft) = &self.draft
        {
            provenance = provenance.child(status("import-selected-name", format!("{} · {}", draft.format.label(), draft.file.name())));
            if draft.review["can_apply"] == true
            {
                let detail = &draft.review["descriptor"];
                let kind = detail["parameter_kind"].as_str().unwrap_or("미정");
                let ports = array(&detail["port_ids"]).len();
                let count = detail["sample_count"].as_u64().map_or_else(|| "미정".to_owned(), |count| format!("{count}개"));
                provenance = provenance.child(status("import-port-summary", format!("{kind} · {ports}포트 · 표본 {count}")));
                if let Some((low, high)) = detail["frequency_min_hz"].as_f64().zip(detail["frequency_max_hz"].as_f64())
                {
                    provenance = provenance.child(status("import-frequency-summary", format!("{low}–{high} Hz")));
                }
                if let ImportFormat::Csv(columns) = &draft.format
                {
                    let (name, mapping) = columns.description();
                    let unit = mapping["frequency_unit"].as_str().unwrap_or("미정");
                    let format = mapping["complex_format"].as_str().unwrap_or("미정");
                    provenance = provenance.child(status("import-mapping-summary", format!("열 대응 {name} · {unit} · {format}")));
                }
            }
        }
        let caution = "파싱 성공만으로 측정 신뢰성이나 안테나 성능을 검증할 수 없습니다.";
        div().w_full().min_w_0().flex().flex_col()
            .child(provenance)
            .child(div().border_t_1().border_color(rgb(0xd5deea)).flex().flex_col().gap_2().p_3()
                .child(section_title("시료와 교정").text_sm())
                .child(status("import-calibration-policy", "기록이 없는 교정과 기준면은 미정으로 둡니다.".to_owned()))
                .child(status("import-save-policy", "등록은 편집 개정을 만듭니다. 프로젝트 저장은 Ctrl+S로 진행합니다.".to_owned()))
                .child(status("import-validation-warning", caution.to_owned())
                    .bg(rgb(0xfff6e8)).text_color(rgb(0x865000)).p_2()))
    }
}
