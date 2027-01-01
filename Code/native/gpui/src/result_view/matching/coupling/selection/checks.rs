//! @brief 시안 77의 필수 조건과 보존 원문을 입력 목록 및 형상·전력 결과에서 분리한다.

use super::{MatchingView, Source, Value, array, number, section_title, show, status, table_with_spans};
use gpui::{Div, Stateful, div, prelude::*, rgb};

/// @brief 양쪽에 명시한 이름만 비교한다. 첫 포트를 다른 포트에 암묵적으로 대응시키지 않는다.
pub(super) fn plane_status(circuit: Option<&Value>, load: &Source) -> &'static str
{
    let descriptor = &load.details["descriptor"];
    if array(&descriptor["port_ids"]).len() != 1
    {
        return "1포트 필요";
    }
    let required = circuit.and_then(|row| row["definition"]["load_reference_plane"].as_str());
    match (required, descriptor["reference_planes"][0].as_str())
    {
        (Some(a), Some(b)) if !a.trim().is_empty() && !b.trim().is_empty() =>
        {
            if a == b
            {
                "일치"
            }
            else
            {
                "불일치"
            }
        }
        _ => "미정",
    }
}

/// @brief 유효한 첫 채널의 수와 미기록·기타 실패를 분리하고 다포트이면 결합 지원으로 표시하지 않는다.
fn summary(report: &Value) -> String
{
    format!("유효 {} · 미기록 {} · 기타 제외 {}",
        number(&report["valid"]), number(&report["missing"]), number(&report["other_invalid"]))
}

/// @brief 첫 표본의 기준 임피던스가 정상이더라도 이후 표본에서 미지원이면 위치를 알린다.
fn references(report: &Value) -> String
{
    match report["first_bad_reference"].as_u64()
    {
        Some(index) => format!("{index}번째 사용 불가"),
        None => "모두 양의 실수".to_owned(),
    }
}

/// @brief 아직 자료가 없을 때도 검토 대상과 미확인 항목을 명시한다.
pub(super) fn requirements(checked: Option<(&Source, &Value)>, plane: Option<&str>) -> Stateful<Div>
{
    let (data, z0, axis, basis) = match checked
    {
        None => ("입력 필요".to_owned(), "미정".to_owned(), "입력 필요".to_owned(), "미정".to_owned()),
        Some((load, report)) =>
        {
            let descriptor = &load.details["descriptor"];
            let count = number(&report["count"]);
            let data = if array(&descriptor["port_ids"]).len() != 1
                || !matches!(descriptor["parameter_kind"].as_str(), Some("S" | "Z"))
            {
                "결합 미지원".to_owned()
            }
            else
            {
                summary(report)
            };
            let basis = if report["basis_issue"].is_null()
            {
                "기록 확인"
            }
            else
            {
                "조건 확인 필요"
            };
            (data, references(report), format!("{count}점 증가 순서"), basis.to_owned())
        }
    };
    let rows = [
        ("complex", "복소 포트 자료", "1포트 S 또는 Z의 실수·허수", data),
        ("z0", "기준 임피던스", "전 주파수의 원래 Z0", z0),
        ("axis", "주파수 (Hz)", "유한값·중복·정렬", axis),
        ("plane", "기준면과 포트", "회로 출력과 원래 부하", plane.unwrap_or("미정").to_owned()),
        ("basis", "파동과 시간 규약", "단일종단·전류 방향·부호", basis),
    ].into_iter().map(|(id, title, check, state)|
    {
        (format!("matching-input-{id}"), vec![title.to_owned(), check.to_owned(), state])
    }).collect();
    table_with_spans("matching-input-requirements", "고정 입력의 필수 조건", &["필수 항목", "확인 내용", "상태"], &[2, 3, 3], rows)
        .text_xs().line_height(gpui::rems(0.98))
}

impl MatchingView
{
    /// @brief 정규 JSON 파일 바이트와 공개 결과 해시, 외부 원문과 정규 HDF5를 구별해 표시한다.
    pub(in crate::result_view::matching) fn load_properties(&self) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2().min_w_0().p_2()
            .child(section_title("입력 원문과 기준").text_sm())
            .child(status("matching-input-boundary",
                "읽기 전용 · 누락한 위상과 표본을 생성하지 않습니다. 보간 및 외삽 없음".to_owned()));
        let Some(load) = &self.coupling.load else
        {
            return panel.child(status("matching-input-unselected",
                "입력 선택 전 · 포트, 기준면과 원본의 복소값을 확인하십시오.".to_owned()));
        };
        let report = &self.coupling.input_report;
        let descriptor = &load.details["descriptor"];
        if let Some(issue) = report["basis_issue"].as_str()
        {
            panel = panel.child(status("matching-input-restriction", issue.to_owned()).bg(rgb(0xfff6e8)).p_2());
        }
        let origin = if report["raw_verified"] == true
        {
            format!("가져온 원문 {}바이트 · 해시 확인", number(&load.entry["raw"]["bytes"]))
        }
        else if load.entry["kind"] == "derived"
        {
            "파생 자료 · 등록된 정규 자료 기준".to_owned()
        }
        else
        {
            "등록된 정규 자료 기준".to_owned()
        };
        let file = &load.entry["dataset"];
        let hdf5 = &load.entry["normalized_hdf5"];
        let descriptor = format!("{} · 단위 {} · 표시 포트 {}", show(&descriptor["parameter_kind"]),
            show(&descriptor["unit"]), show(&descriptor["port_ids"][0]));
        panel.child(status("matching-input-origin", origin))
            .child(status("matching-input-channel", descriptor))
            .child(status("matching-input-revision", format!("조회 개정 {}", show(&load.details["source"]["revision_id"]))))
            .child(load.provenance())
            .child(load.input_origin())
            .child(status("matching-input-json", format!("정규 JSON {}바이트 · 파일 SHA-256 {}",
                number(&file["bytes"]), show(&file["sha256"]))))
            .when(report["hdf5_verified"] == true, |panel| panel.child(status("matching-input-hdf5",
                format!("정규 HDF5 {}바이트 · SHA-256 확인 {}", number(&hdf5["bytes"]), show(&hdf5["sha256"])))))
    }
}
