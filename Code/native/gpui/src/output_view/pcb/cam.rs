//! @brief 같은 검토의 드릴 원문과 전층 제조 Job을 읽는다.

use super::*;

impl OutputView
{
    /// @brief 추정한 파일명이나 레이어 수를 넣지 않고 코어의 Job 원문을 표시한다.
    pub(super) fn job_rows(&self) -> Div
    {
        let job = &self.preview["desktop_cam"]["job"];
        let files = rows(&job["FilesAttributes"]);
        let mut section = div().flex().flex_col().gap_1().child(label("pcb-job-heading","파일 · 제조 역할 · 극성".to_owned()));
        if files.is_empty()
        {
            return section.child(label("pcb-job-review-blocked","이 원본의 제조 파일 목록을 확정하지 못했습니다.".to_owned()));
        }
        section = section.child(label("pcb-job-planned",
            format!("생성 전 · 제조 파일 {}개와 검증·원본 자료 3개 예정",files.len()+1)));
        if let (Some(width),Some(height)) = (job["GeneralSpecs"]["Size"]["X"].as_f64(),job["GeneralSpecs"]["Size"]["Y"].as_f64())
        {
            section = section.child(label("pcb-job-board-size",format!("기판 {width} × {height} mm · 도체층 {} · 기판 원점",
                job["GeneralSpecs"]["LayerNumber"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}개")))));
        }
        for (index,row) in files.iter().enumerate()
        {
            let path = row["Path"].as_str().unwrap_or("파일 이름 미정");
            let (role, polarity) = cam_file_attributes(row);
            section = section.child(label(format!("pcb-cam-file-{index}"),format!("{path} · {role} · {polarity}")));
        }
        section.child(label("pcb-cam-job-file","fabrication.gbrjob · 전층 제조 Job과 적층".to_owned()))
            .child(label("pcb-cam-sidecar","sidecar.json · 고정 원본 및 사용자 편집값".to_owned()))
            .child(label("pcb-cam-validation","validation.json · 파일 읽기 검수 기록".to_owned()))
            .child(label("pcb-cam-manifest","manifest.json · 원본과 포함 파일의 해시".to_owned()))
    }
}

/// @brief 같은 Job 자료의 파일 역할과 극성을 Gerber 및 묶음에서 보여 준다.
pub(super) fn cam_file_attributes(file: &Value) -> (&str,&str)
{
    let role = file["FileFunction"].as_str().unwrap_or("역할 미정");
    let polarity = match file["FilePolarity"].as_str()
    {
        Some("Positive") => "양 극성",
        Some("Negative") => "음 극성",
        _ => "극성 미정",
    };
    (role,polarity)
}

/// @brief 미기록 수치는 미정으로 두고 영과 구분한다.
pub(super) fn mm(value: &Value) -> String
{
    let Some(amount) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let text = format!("{amount:.6}");
    format!("{} mm",text.trim_end_matches('0').trim_end_matches('.'))
}
