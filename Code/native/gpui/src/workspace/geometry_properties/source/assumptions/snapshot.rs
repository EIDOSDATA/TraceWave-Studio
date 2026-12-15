//! @brief 현재 카드를 다시 적용하지 않고 선택한 채택 기록의 이름과 직접 입력 근거를 읽는다.

use gpui::prelude::*;
use super::super::quantity;
use super::target;
use super::{Div, Project, Uuid, Value, div, label, rows, table::{self, Row}, text};

pub(super) struct Snapshot
{
    pub(super) inputs: Vec<Row<3>>,
    targets: Vec<target::Link>,
}

/// @brief 해시 대조를 마친 출처의 개정과 동일한 개정만 보조 조회에 사용한다.
pub(super) fn read(project: &Project, revision: Uuid, report: &Value) -> Result<Snapshot, String>
{
    if report["adoption"].is_null()
    {
        return Err("연결된 채택 기록이 없습니다.".to_owned());
    }
    if project.head() != revision || report["revision_id"] != revision.to_string()
    {
        return Err("편집 개정이 달라졌습니다. 출처를 다시 열어 주세요.".to_owned());
    }
    let document = project.read_revision(revision).map_err(|error| error.to_string())?;
    collect(&document, report).map_err(str::to_owned)
}

/// @brief 같은 PDF를 참조하는 두 카드가 있어도 선택한 도체의 인스턴스와 두 해시가 모두 같아야 한다.
pub(super) fn collect(document: &Value, report: &Value) -> Result<Snapshot, &'static str>
{
    let record = &report["adoption"];
    let instances = rows(&document["extensions"]["rfad.template-origin"]["instances"]);
    let mut matches = instances.iter().filter(|item| item["id"] == record["instance_id"]);
    let Some(item) = matches.next() else
    {
        return Err("현재 개정에 채택 기록이 없습니다.");
    };
    if matches.next().is_some() || !record["instance_id"].is_string()
        || !record["record_hash"].is_string() || !record["source_hash"].is_string()
        || item["record_hash"] != record["record_hash"] || item["source_document_hash"] != record["source_hash"]
        || document["revision_id"] != report["revision_id"] || item["base_revision"] != record["base_revision"]
        || item["card"]["evidence"] != record["evidence"]
        || !rows(&item["objects"]["geometry"]).iter().any(|geometry| geometry["id"] == report["geometry_id"])
    {
        return Err("도체와 채택 기록을 대응할 수 없습니다. 입력 출처와 목표 연결을 표시하지 않습니다.");
    }
    let fields = rows(&item["card"]["input_fields"]);
    let mut inputs = Vec::new();
    for (index, row) in rows(&record["values"]).iter().enumerate()
    {
        let field = fields.get(index).filter(|field| field["label"] == row["label"])
            .and_then(|field| field["key"].as_str()).ok_or("채택 당시의 입력 순서와 이름을 확인할 수 없습니다.")?;
        let input = &item["requested_inputs"][field];
        let status = match input["source"].as_str()
        {
            Some("card") => "원문 채택".to_owned(),
            Some("initial_estimate") => "초기식 채택".to_owned(),
            _ if input["value"].is_string() && input["unit"].is_string() =>
            {
                format!("직접 입력 {} {}", text(&input["value"]), text(&input["unit"]))
            }
            _ => "입력 근거 미정".to_owned(),
        };
        inputs.push(Row {
            id: format!("geometry-source-input-{index}"),
            fields: [
                text(&row["label"]).to_owned(),
                format!("원문 {} · 채택 {} · 현재 {}", quantity(&row["original"]), quantity(&row["adopted"]), quantity(&row["current"])),
                format!("{status} · {}", text(&row["status"])),
            ],
            warning: row["status"] == "현재 개정에 없음",
        });
    }
    Ok(Snapshot { inputs, targets: target::links(item, document) })
}

impl Snapshot
{
    /// @brief 채택한 목표의 한계만 첫 화면에 놓고 전체 식별자는 입력 근거 곁에 유지한다.
    pub(super) fn target_summaries(&self) -> impl Iterator<Item = gpui::Stateful<Div>> + '_
    {
        self.targets.iter().enumerate().filter_map(|(index, link)| link.summary(index))
    }

    /// @brief 목표 대역의 출처·변경 이력에서 대조할 식별자와 함께 현재 수량을 표시한다.
    pub(super) fn render(&self) -> Div
    {
        div().min_w_0().flex().flex_col().gap_1()
            .children(self.targets.iter().enumerate().map(|(index, item)|
            {
                label(format!("geometry-source-target-{index}"), item.detail.clone())
            }))
            .when(!self.inputs.is_empty(), |view|
            {
                view.child(table::render("geometry-assumptions-inputs", "채택 당시 입력의 출처와 현재 값",
                    ["입력", "원문과 채택값, 현재값", "입력 근거와 상태"], self.inputs.clone()))
            })
    }
}
