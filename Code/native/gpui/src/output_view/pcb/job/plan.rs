//! @brief 봉인 원본을 검토한 제조 Job에서 경로·역할·적층과 미실행 상태를 구분한다.

use super::*;
use table::Row;

/// @brief 명세를 펴거나 보존 출력에서 돌아온 직후에도 세 가지 판정을 함께 읽을 수 있게 한다.
pub(super) fn heading(title: &str) -> String
{
    format!("{title} · 생성 전 · 검수 미실행 · 제조 승인 미정")
}

/// @brief 전체 두께와 현재 봉인 원본을 같은 위치에 표시한다. 적층 합산으로 누락값을 채우지 않는다.
pub(super) fn board_summary(job: &Value, snapshot: Option<&Value>) -> String
{
    let thickness = job["GeneralSpecs"]["BoardThickness"].as_f64()
        .map_or_else(|| "미기록".to_owned(), |n| format!("{n} mm"));
    let source = snapshot.and_then(|item| short_id(&item["snapshot_id"])).unwrap_or_else(|| "미기록".to_owned());
    format!("기판 전체 두께 {thickness} · 봉인 원본 {source}")
}

/// @brief 기판 치수나 층 수가 없는 경우 임의의 숫자를 채우지 않는다.
pub(super) fn dimensions(job: &Value) -> Option<String>
{
    let spec = &job["GeneralSpecs"];
    let x = spec["Size"]["X"].as_f64()?;
    let y = spec["Size"]["Y"].as_f64()?;
    let layers = spec["LayerNumber"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}개"));
    Some(format!("기판 {x} × {y} mm · 도체층 {layers} · 기판 원점"))
}

/// @brief Job의 선언 순서 뒤에 실제 CAM 발행기가 추가할 네 항목만 기재한다.
pub(super) fn entries(files: &[Value]) -> Vec<Row>
{
    let mut rows = Vec::with_capacity(files.len() + 4);
    for (index, file) in files.iter().enumerate()
    {
        let path = file["Path"].as_str().unwrap_or("파일 이름 미정");
        let (role, polarity) = cam::cam_file_attributes(file);
        let detail = if path.ends_with(".xnc")
        {
            format!("{role} · Job 표기 {polarity}")
        }
        else
        {
            format!("{role} · {polarity}")
        };
        rows.push(Row
        {
            id:format!("pcb-cam-file-{index}"),
            description:format!("{path} · {role} · {polarity} · 생성 전 · 미실행"),
            cells:[path.to_owned(),detail,"생성 전".to_owned(),"미실행".to_owned()],
        });
    }
    for (id,name,role) in [
        ("pcb-cam-job-file","fabrication.gbrjob","전층 제조 Job과 적층"),
        ("pcb-cam-validation","validation.json","파일 읽기 검수 기록"),
        ("pcb-cam-sidecar","sidecar.json","고정 원본 및 사용자 편집값"),
        ("pcb-cam-manifest","manifest.json","원본과 포함 파일의 해시"),
    ]
    {
        rows.push(Row
        {
            id:id.to_owned(),
            description:format!("{name} · {role} · 생성 전 · 미실행"),
            cells:[name,role,"생성 전","미실행"].map(str::to_owned),
        });
    }
    rows
}

/// @brief 다른 교환 후보와 제조사 승인 자료가 현재 Job에 포함됐다고 추측하지 않는다.
pub(super) fn limits(files: &[Value]) -> Div
{
    let xnc = files.iter().any(|file| file["Path"].as_str().is_some_and(|name| name.ends_with(".xnc")));
    div().min_w_0().flex().flex_col().gap_1().p_2().bg(rgb(0xfff6e8))
        .child(label("pcb-job-scope",
            "아직 생성 전입니다. 파일별 해시와 검수 결과는 보존 출력에서 확인하십시오. 제조 승인 미정.".to_owned()))
        .when(xnc, |area| area.child(label("pcb-job-drill-scope",
            "XNC의 극성은 Job에 적힌 값입니다. Excellon 개별 열기와 전체 Job 수신은 따로 확인해야 합니다.".to_owned())))
}

/// @brief 적층 이름·역할과 두께는 Job에서 읽으며 사용자 RF 조건은 보존 파일의 범위로 안내한다.
pub(super) fn specifications(job: &Value, state: &Review, snapshot: Option<&Value>) -> Div
{
    let title = heading("전층 제조 Job의 적층과 인계 범위");
    let header = div().id("pcb-job-specs").accessibility_id("pcb-job-specs")
        .role(Role::Group).aria_label(title.clone())
        .border_1().border_color(rgb(0xd5deea)).px_2().py_1().bg(rgb(0xf4f7fb))
        .focus(|style| style.border_color(rgb(0x1464ce)))
        .child(title);
    let layers = rows(&job["MaterialStackup"]);
    let thickness = |value: &Value| value.as_f64().map_or_else(|| "두께 미기록".to_owned(), |n| format!("{n} mm"));
    div().min_w_0().flex().flex_col().gap(px(3.))
        .child(state.specs.track_section(header))
        .child(label("pcb-job-thickness",board_summary(job,snapshot)))
        .when(layers.is_empty(), |area| area.child(label("pcb-job-stack-empty","적층 명세 미기록".to_owned())))
        .children(layers.iter().enumerate().map(|(index,layer)|
        {
            let name = layer["Name"].as_str().unwrap_or("이름 미기록");
            let kind = layer["Type"].as_str().unwrap_or("역할 미기록");
            label(format!("pcb-job-stack-{index}"),format!("{name} · {kind} · {}", thickness(&layer["Thickness"])))
        }))
        .child(label("pcb-job-handoff",
            "RF 조건과 편집값은 sidecar.json에 보존합니다. IPC-2581C와 ODB++ 후보, 제조사 인계는 별도로 검토하십시오.".to_owned()))
}
