//! @brief 검증한 고정 주파수 표본과 설계 근거에서 인계 보고서를 만든다.

mod exchange;

use super::*;
use crate::inspection::decode_reflection;
use crate::project::result_conditions::display_significant_number as significant;

pub(super) const GRAPH_FILE: &str = "report-s11-v1.svg";

#[derive(Serialize)]
pub(super) struct SolverReport
{
    items: Vec<Detail>,
    total: usize,
}

#[derive(Serialize)]
struct Detail
{
    id: Uuid,
    artifact: Value,
    #[serde(flatten)]
    data: DetailData,
}

#[derive(Serialize)]
#[serde(tag = "state",rename_all = "snake_case")]
enum DetailData
{
    Missing,
    Verified
    {
        case_sha256: String,
        settings: Value,
        omissions: Vec<Value>,
        s11_db_by_frequency_hz: Vec<(f64,Option<f64>)>,
    },
}

/// @brief 같은 스냅샷에 있는 실제 해석 파일에서 보존 표본을 읽는다.
pub(super) fn solver_details(project: &Project, rows: &[Evidence]) -> Result<SolverReport>
{
    let candidates = rows.iter().filter(|item| item.kind == Kind::SolverResult);
    let total = candidates.clone().count();
    let items = candidates.take(12).map(|row| solver_detail(project,row)).collect::<Result<Vec<_>>>()?;
    Ok(SolverReport {items,total})
}

fn solver_detail(project: &Project, row: &Evidence) -> Result<Detail>
{
    let raw = match project.read_solver_output(row.id,&row.artifact)
    {
        Ok(raw) => raw,
        Err(Error::MissingArtifact(_)) => return Ok(Detail {id:row.id,artifact:row.artifact.clone(),data:DetailData::Missing}),
        Err(error) => return Err(error),
    };
    let network: Value = serde_json::from_slice(&raw)?;
    let recorded = &network["provenance"];
    let job = project.completed_solver_job(row.id)?;
    let Operation::SolverRun {prepared_plan,..} = &job.operation else
    {
        return Err(Error::Integrity("보고서 해석의 봉인 실행 계획이 없습니다."));
    };
    let prepared = project.read_solver_artifact(prepared_plan)?;
    let reference = &prepared["analysis_plan"];
    let plan = project.read_solver_artifact(reference)?;
    let case = recorded["case_sha256"].as_str().filter(|value| crate::archive::valid_digest(value))
        .ok_or(Error::Integrity("보고서 해석의 원래 계산 사례 해시가 없습니다."))?;
    if recorded["run_id"] != json!(row.id) || recorded["project_id"] != json!(project.id())
        || recorded["prepared_plan_id"] != prepared["prepared_plan_id"] || recorded["prepared_plan_hash"] != prepared_plan["content_hash"]
        || recorded["analysis_plan_id"] != plan["plan_id"] || prepared["snapshot"] != plan["snapshot"]
        || recorded["source_hash"] != plan["snapshot"]["content_hash"]
    {
        return Err(Error::Integrity("해석 결과가 보고서의 고정 계산 원본에 속하지 않습니다."));
    }
    let settings = plan["case"]["settings"].as_object().ok_or(Error::Integrity("봉인한 해석 입력 설정 객체가 없습니다."))?;
    let omissions = rows_or_empty(&plan["model_report"]["omissions"])?.iter()
        .chain(rows_or_empty(&plan["physical_setup_omissions"])?).cloned().collect();
    let reflection = decode_reflection(&network)?;
    let samples = reflection.samples.iter().take(201).map(|sample| (sample.frequency_hz,sample.magnitude_db())).collect();
    Ok(Detail {id:row.id,artifact:row.artifact.clone(),data:DetailData::Verified {
        case_sha256:case.to_owned(),settings:Value::Object(settings.clone()),omissions,s11_db_by_frequency_hz:samples,
    }})
}

/// @brief 계정과 도구 없이 읽을 수 있는 같은 고정 근거의 UTF-8 표를 작성한다.
pub(super) fn markdown(project: &Project, report: &Value, details: &SolverReport, graph: bool) -> Result<Vec<u8>>
{
    let fixed = |key: &str| report[key].as_str().unwrap_or_default();
    let mut lines = vec!["# TraceWave Studio 인계 보고서".to_owned(),String::new(),
        format!("프로젝트 {}",label(fixed("project_name"))),format!("개정 `{}`",fixed("revision_id")),
        format!("스냅샷 `{}`",fixed("snapshot_id")),format!("내용 SHA256 `{}`",fixed("content_hash")),
        String::new(),"제작 및 실측 검증 미확립".to_owned(),String::new(),
        "| 종류 | 이름 | 기록 상태 | 파일 사본 |".to_owned(),"| --- | --- | --- | --- |".to_owned()];
    let outputs = exchange::Outputs::new(project);
    for row in rows_or_empty(&report["items"])?
    {
        let mut cells = ["kind","name","status","copy_state"].map(|key| label(row[key].as_str().unwrap_or_default()));
        if let Some(name) = outputs.label(row)
        {
            cells[1] = label(&name);
        }
        lines.push(format!("| {} |",cells.join(" | ")));
    }
    if details.total > 0
    {
        lines.extend([String::new(),"## 해석 조건, 누락 및 출처".to_owned(),String::new(),
            format!("기록한 해석 {}개 / 같은 스냅샷의 총 {}개",details.items.len(),details.total)]);
        for item in &details.items
        {
            lines.extend([String::new(),format!("### {}",item.id),String::new(),
                format!("결과 SHA-256 {}",item.artifact["sha256"].as_str().unwrap_or_default())]);
            let DetailData::Verified {case_sha256,settings,omissions,s11_db_by_frequency_hz} = &item.data else
            {
                lines.push("결과 파일 누락".to_owned());
                continue;
            };
            lines.extend([format!("계산 입력 SHA-256 {case_sha256}"),String::new(),
                "| 해석 조건 | 당시 값 |".to_owned(),"| --- | --- |".to_owned()]);
            if let Some(settings) = settings.as_object()
            {
                for (key,value) in settings.iter().collect::<BTreeMap<_,_>>()
                {
                    lines.push(format!("| {} | {} |",label(key),json_label(value)?));
                }
            }
            lines.extend([String::new(),format!("생략 {}건",omissions.len())]);
            for value in omissions
            {
                lines.push(format!("- {}",json_label(value)?));
            }
            let actual = s11_db_by_frequency_hz.iter().filter_map(|(frequency,value)| Some((*frequency,(*value)?)));
            if let Some((frequency,value)) = actual.clone().min_by(|a,b| a.1.total_cmp(&b.1))
            {
                lines.extend([String::new(),format!("S11 {}점, 최저 {} dB @ {} Hz",actual.count(),significant(value,4),significant(frequency,9)),
                    "주파수별 S11 수치와 출처 파일 참조는 report.json에 있습니다.".to_owned()]);
            }
        }
    }
    if graph
    {
        lines.extend([String::new(),"## 주파수별 S11 그래프".to_owned(),String::new(),
            format!("![실제 주파수와 S11 dB]({GRAPH_FILE})"),String::new(),
            "표본이 없거나 크기가 0인 위치에서 선을 끊습니다. 수치는 report.json에 있습니다.".to_owned()]);
    }
    lines.extend([String::new(),"## 적용 범위".to_owned(),String::new()]);
    lines.extend(LIMITATIONS.iter().map(|note| format!("- {}",label(note))));
    lines.push(String::new());
    Ok(lines.join("\n").into_bytes())
}

fn json_label(value: &Value) -> Result<String>
{
    let raw = canonical_bytes(value)?;
    let text = std::str::from_utf8(&raw).map_err(|_| Error::Integrity("인계 보고서의 UTF-8 원문이 다릅니다."))?;
    Ok(label(text))
}

fn label(input: &str) -> String
{
    let compact = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut output = String::new();
    for ch in compact.chars()
    {
        match ch
        {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '\\' | '|' | '`' | '[' | ']' =>
            {
                output.push('\\');
                output.push(ch);
            }
            _ => output.push(ch),
        }
    }
    output
}

/// @brief 실제 표본 점과 연결된 구간만 SVG에 기록한다.
pub(super) fn plot(report: &SolverReport) -> Option<Vec<u8>>
{
    let mut panels = Vec::new();
    let mut count = 0;
    for detail in &report.items
    {
        if let DetailData::Verified {s11_db_by_frequency_hz,..} = &detail.data
            && s11_db_by_frequency_hz.iter().any(|(_,value)| value.is_some())
        {
            panels.extend(plot_panel(detail.id,s11_db_by_frequency_hz,count*221));
            count += 1;
        }
    }
    if count == 0
    {
        return None;
    }
    let height = count*221;
    let mut lines = vec![format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"790\" height=\"{height}\" viewBox=\"0 0 790 {height}\" role=\"img\">"),
        "<title>S11 by frequency</title>".to_owned(),format!("<rect width=\"790\" height=\"{height}\" fill=\"#fff\"/>"),
        "<g fill=\"#1e293b\" font-family=\"sans-serif\" font-size=\"13\">".to_owned()];
    lines.extend(panels);
    lines.extend(["</g>".to_owned(),"</svg>".to_owned(),String::new()]);
    Some(lines.join("\n").into_bytes())
}

fn plot_panel(id: Uuid, series: &[(f64,Option<f64>)], top: usize) -> Vec<String>
{
    let values = series.iter().filter_map(|(_,value)| *value);
    let [mut low,mut high] = [values.clone().reduce(f64::min).unwrap_or_default(),values.reduce(f64::max).unwrap_or_default()];
    low = (low/5.0).floor()*5.0;
    high = (high/5.0).ceil()*5.0;
    if low == high
    {
        low -= 5.0;
        high += 5.0;
    }
    let first = series.first().map_or(0.0,|sample| sample.0);
    let last = series.last().map_or(first,|sample| sample.0);
    let mut panel = vec![format!("<g transform=\"translate(0 {top})\">"),format!("<text x=\"26\" y=\"23\">S11 | {id}</text>"),
        "<text x=\"23\" y=\"53\">dB</text>".to_owned(),"<path d=\"M102 43 V164 H748\" fill=\"none\" stroke=\"#64748b\"/>".to_owned()];
    for tick in 0..=4
    {
        let fraction = f64::from(tick)/4.0;
        let y = 164.0-121.0*fraction;
        let text_y = y+4.0;
        let value = low+(high-low)*fraction;
        panel.push(format!("<text x=\"94\" y=\"{text_y}\" text-anchor=\"end\">{value}</text>"));
        panel.push(format!("<path d=\"M102 {y} H748\" stroke=\"#cbd5e1\"/>"));
    }
    let ticks = if first == last {&[0.5][..]} else {&[0.0,0.25,0.5,0.75,1.0]};
    for &fraction in ticks
    {
        let x = 102.0+646.0*fraction;
        let ghz = significant((first+(last-first)*fraction)*1e-9,9);
        panel.push(format!("<text x=\"{x}\" y=\"184\" text-anchor=\"middle\">{ghz}</text>"));
    }
    panel.push("<text x=\"748\" y=\"205\" text-anchor=\"end\">GHz</text>".to_owned());
    let mut last_point = false;
    let mut path = Vec::new();
    let mut points = Vec::new();
    for &(frequency,value) in series
    {
        let Some(value) = value else
        {
            last_point = false;
            continue;
        };
        let fraction = if first == last {0.5} else {(frequency-first)/(last-first)};
        let x = 102.0+646.0*fraction;
        let y = 164.0-121.0*(value-low)/(high-low);
        let command = if last_point {'L'} else {'M'};
        path.push(format!("{command}{x:.3} {y:.3}"));
        points.push(format!("<circle cx=\"{x:.3}\" cy=\"{y:.3}\" r=\"1.6\"/>"));
        last_point = true;
    }
    panel.push(format!("<path d=\"{}\" fill=\"none\" stroke=\"#1d4ed8\" stroke-width=\"2\"/>",path.join(" ")));
    panel.push("<g fill=\"#1d4ed8\">".to_owned());
    panel.extend(points);
    panel.extend(["</g>".to_owned(),"</g>".to_owned()]);
    panel
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn plot_breaks_the_line_at_an_unknown_sample()
    {
        let report = SolverReport {total:1,items:vec![Detail {id:Uuid::nil(),artifact:Value::Null,data:DetailData::Verified {
            case_sha256:String::new(),settings:Value::Null,omissions:Vec::new(),
            s11_db_by_frequency_hz:vec![(1e9,Some(-13.0)),(1.4e9,None),(1.6e9,Some(-21.0)),(2e9,Some(-15.0))],
        }}]};
        let svg = String::from_utf8(plot(&report).expect("유효한 보고서 점")).expect("SVG UTF-8");
        let curve = svg.lines().find(|line| line.contains("stroke-width=\"2\"")).expect("보고서의 S11 곡선");
        assert_eq!(curve.matches('M').count(),2);
        assert_eq!(curve.matches('L').count(),1);
        assert_eq!(svg.matches("<circle ").count(),3);
    }
}
