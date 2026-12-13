//! @brief 고정 PCB의 실제 도체와 사용 제조층으로 전체 CAM 검토를 만든다.

use super::{Board, RESPONSE_BYTES, diagnostic, id, records};
use crate::project::Project;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::project) mod input;
mod drill_review;
mod model;
mod publication;
mod reader;
mod writer;

pub(crate) const CAM_PROFILE: &str = "rfad.exchange.cam/0.1";
pub(crate) const CAM_FORMAT: &str = "gerber_job";
const PRODUCER: &str = "tracewave.cam/0.1";

fn review_hash(snapshot: &Value, options: &Value) -> Result<String>
{
    canonical_hash(&json!({"profile":CAM_PROFILE,"format":CAM_FORMAT,"snapshot":snapshot,"options":options,"producer":PRODUCER}))
}

impl Project
{
    /// @brief 선택 순서는 파일명과 검토 토큰에, 표시 층은 화면 내용에만 반영한다.
    pub(crate) fn pcb_cam_preview(&self, input: &Value) -> Result<Value>
    {
        let snapshot = self.board_snapshot(input)?;
        let document = self.frozen_source(&snapshot)?;
        let options = &input["options"];
        let mut result = json!({"project_id":document["project_id"],"revision_id":snapshot["revision_id"],"snapshot":snapshot,
            "profile":CAM_PROFILE,"format":CAM_FORMAT,"options":options,"status":"preview_only","can_build":false,
            "review_hash":null,"pages":[],"issues":[]});
        let order = records(&options["layer_ids"]);
        let layer = input.get("view_layer_id");
        match Board::read_for(&document,&snapshot,Some(order)).and_then(|board| {
            let preview = board.preview_with(layer,false)?;
            Ok((preview,model::Model::read(&board,order)))
        })
        {
            Ok((preview,model)) =>
            {
                result.as_object_mut().expect("CAM 검토 응답은 객체입니다.")
                    .extend(preview.as_object().expect("CAM 화면 내용은 객체입니다.").clone());
                result["review_hash"] = json!(review_hash(&snapshot,options)?);
                result["runtime_configured"] = json!(true);
                result["can_build"] = json!(model.is_ok());
                if let Err(error) = model
                {
                    result["issues"] = json!([diagnostic(&error)]);
                }
                result["manufacturing_verified"] = json!(false);
                result["physics_verified"] = json!(false);
                result["notice"] = json!("고정 스냅샷의 출력 검토입니다. 제작 조건과 실측 정확도의 합격을 뜻하지 않습니다.");
            }
            Err(error) =>
            {
                result["issues"] = json!([diagnostic(&error)]);
            }
        }
        if canonical_bytes(&result)?.len() > RESPONSE_BYTES
        {
            return Err(Error::Resource("CAM 미리보기가 768 KiB 전송 상한을 초과했습니다."));
        }
        Ok(result)
    }

    /// @brief 실제 원문의 비아와 가공 홀을 표시하고 Job에서 생성할 파일 목록을 제공한다.
    pub(in crate::project) fn desktop_cam_details(&self, input: &Value) -> Result<Value>
    {
        let snapshot = self.board_snapshot(input)?;
        let document = self.frozen_source(&snapshot)?;
        let order = records(&input["options"]["layer_ids"]);
        let board = Board::read_for(&document,&snapshot,Some(order))?;
        let mut drills = Vec::new();
        for (hole, source) in board.holes.iter().zip(records(&document["pcb"]["holes"]))
        {
            let identity = id(hole)?;
            drills.push(json!({"id":identity,"name":board.names.get(identity),"kind":hole["shape"]["kind"],
                "span":drill_review::span(&board.conductors, source),
                "plating":hole["plating"]["state"],"tool_diameter_mm":hole["tool_diameter_mm"],
                "plating_thickness_mm":hole["plating"]["thickness_mm"],
                "finished_diameter_mm":hole["shape"]["diameter_mm"],
                "finished_length_mm":hole["shape"]["finished_length_mm"],"finished_width_mm":hole["shape"]["finished_width_mm"]}));
        }
        for via in records(&document["geometry"]).iter().filter(|row|
        {
            row["kind"] == "via" && row["include_in_export"] == true && row["role"] != "keepout"
        })
        {
            let identity = id(via)?;
            let length = |field: &str| super::quantity(&document,&via[field],"length","mm");
            drills.push(json!({"id":identity,"name":board.names.get(identity),"kind":"via","plating":"plated",
                "span":drill_review::span(&board.conductors, via),
                "finished_diameter_mm":length("finished_hole_diameter")?,"tool_diameter_mm":length("tool_hole_diameter")?,
                "plating_thickness_mm":length("plating_thickness")?}));
        }
        let model = model::Model::read(&board,order).ok();
        if let Some(model) = &model
        {
            let mut output_by_object = BTreeMap::new();
            for (file,set) in &model.drills
            {
                for object in &set.objects
                {
                    output_by_object.insert(object.id.as_str(),json!({"file":file,"function":set.function,
                        "path":drill_review::path(&object.shape),
                        "finished_width_mm":object.width as f64/model::UNITS}));
                }
            }
            for row in &mut drills
            {
                if let Some(output) = row["id"].as_str().and_then(|source| output_by_object.remove(source))
                {
                    row["output"] = output;
                }
            }
        }
        Ok(json!({"drills":drills,"job":model.map(|model| model.job)}))
    }
}

/// @brief 실제 도체와 사용 제조층 전체가 한 번씩 나타나는지 확인하고 파일명을 확정한다.
pub(super) fn layer_targets<'a>(conductors: &[&'a Value], artwork: &'a [Value], order: &[Value]) -> Result<BTreeMap<&'a str,String>>
{
    let eligible = conductors.iter().copied().chain(artwork.iter().filter(|row| row["use_state"] == "used"))
        .map(id).collect::<Result<BTreeSet<_>>>()?;
    if eligible.len() != order.len()
    {
        return Err(Error::Reference("Job 패키지에는 모든 명시 도체층과 사용 중인 마스크/페이스트 층을 함께 선택하십시오."));
    }
    let mut targets = BTreeMap::new();
    for (index, layer) in order.iter().enumerate()
    {
        let source = eligible.get(layer.as_str().unwrap_or_default())
            .ok_or(Error::Reference("Job 패키지에는 모든 명시 도체층과 사용 중인 마스크/페이스트 층을 함께 선택하십시오."))?;
        if targets.insert(*source,format!("layer-{:02}.gbr",index+1)).is_some()
        {
            return Err(Error::Schema("CAM 출력 층이 중복되었습니다."));
        }
    }
    Ok(targets)
}

/// @brief CAM 평면에는 쓰지 않는 부품 소유와 금지 규칙을 원문 범위에 표시한다.
pub(super) fn omissions(pcb: &Value) -> impl Iterator<Item=Value>
{
    [("footprints","sidecar_only_footprint_ownership","패턴 기하는 출력; 부품 소유와 핀 편집 의미는 원문 sidecar에 보존"),
        ("keepouts","sidecar_only_keepout_rule","배치/배선 금지 규칙은 원문 sidecar에 보존; CAM 기하로 변환하지 않음")]
        .into_iter().flat_map(|(collection,reason,label)| records(&pcb[collection]).iter().map(move |row| {
            json!({"id":row["id"],"reason":reason,"reason_label":label,"name":row["name"],"name_state":"stored","label":row["name"]})
        }))
}
