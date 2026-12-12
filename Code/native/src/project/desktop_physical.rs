//! @brief 데스크톱 물리 구성의 조회와 검토를 공개 편집과 같은 개정 기록자에 연결한다.

use super::{Project, PublicEdit, PublicRequest};
use crate::physical_setup::{self, Section, StepAdmission};
use crate::{Error, MoveReceipt, Result, canonical_hash};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

/// @brief 검토와 적용이 같은 입력만 허용하도록 하고 임의 STEP 토큰은 차단한다.
fn physical_input(edit: &Value) -> Result<Value>
{
    const FIELDS: [&str; 5] = ["section", "record_id", "operation", "changes", "reason"];
    let mut input = edit.as_object().filter(|fields|
    {
        fields.len() == FIELDS.len() && FIELDS.iter().all(|key| fields.contains_key(*key))
    }).cloned().ok_or(Error::Schema("물리 구성 편집의 입력 필드가 다릅니다."))?;
    input.insert("step_token".into(), Value::Null);
    Ok(Value::Object(input))
}

impl Project
{
    /// @brief 지정한 현재 개정에서 공개 물리 구성과 같은 편집 필드 및 단면을 조회한다.
    pub fn desktop_physical_setup(
        &self,
        expected: Uuid,
        section: &str,
        record_id: Option<Uuid>,
        cad_configured: bool,
    ) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 물리 구성을 다시 조회하십시오."));
        }
        let section = Section::parse(&json!(section))?;
        let selection = section.selection(&json!(record_id))?;
        physical_setup::read(&self.read_revision(expected)?, section, selection, cad_configured)
    }

    /// @brief 실제 활성 환경을 바꾸지 않고 선택한 환경의 외부 물체와 해석 제외 이유를 조회한다.
    /// @param selected 기준 PCB만 확인할 때는 None을 지정한다.
    pub fn desktop_scenario_selection(&self, expected: Uuid, selected: Option<Uuid>) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 설치 시나리오를 다시 선택하십시오."));
        }
        let document = self.read_revision(expected)?;
        let mut setup = physical_setup::model(&document)?;
        let active = setup["active_scenario_id"].clone();
        let chosen = physical_setup::record(&setup, Section::Scenario, selected)?;
        setup["active_scenario_id"] = json!(selected);
        let parts = setup["parts"].as_array().into_iter().flatten()
            .filter(|item| selected.is_some() && item["scenario_id"] == setup["active_scenario_id"])
            .map(|item|
            {
                json!({
                    "id": item["id"], "name": item["name"], "kind": item["kind"],
                    "visible": item["visible"], "include_in_export": item["include_in_export"],
                    "include_in_em": item["include_in_em"],
                })
            }).collect::<Vec<_>>();
        Ok(json!({
            "revision_id": expected, "active_scenario_id": active, "selected_scenario_id": selected,
            "selected_name": chosen["name"], "source_refs": chosen["source_refs"],
            "parts": parts, "em_status": physical_setup::em_exclusions(&setup)?,
        }))
    }

    /// @brief 기본 적층도 표면층과 같은 편집·검토 규칙으로 계산한다.
    pub fn preview_desktop_stack(
        &self,
        expected: Uuid,
        changes: &Value,
        reason: &str,
    ) -> Result<Value>
    {
        self.preview_desktop_physical_setup(expected, &json!({
            "section": "stack",
            "record_id": null,
            "operation": "set",
            "changes": changes,
            "reason": reason,
        }))
    }

    /// @brief 실제로 적용할 요청을 복사한 후 단면, 출처, 해석 제외 상태를 검토한다.
    /// @details 신규 레코드의 검토 ID는 이 응답에만 유효하며 적용할 때 전달하지 않는다.
    pub fn preview_desktop_physical_setup(&self, expected: Uuid, edit: &Value) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 물리 구성을 다시 검토하십시오."));
        }
        let document = self.read_revision(expected)?;
        if document["schema_version"] != "rfad.project/0.6"
        {
            return Err(Error::Version("현재 저장 형식의 개정에서 물리 구성을 편집할 수 있습니다."));
        }
        let input = physical_input(edit)?;
        let section = Section::parse(&input["section"])?;
        let update = physical_setup::prepare(&document, &input, StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: self.has_cad_work(),
        })?;
        let selection = if input["operation"] == "remove"
        {
            None
        }
        else
        {
            update.changed_ids.first().copied()
        };
        physical_setup::read(&update.document, section, selection, false)
    }

    /// @brief STEP 교체가 필요 없는 구역 편집을 동일한 공개 검증·영수증·실행 취소 경로에 한 번 게시한다.
    /// @param expected 편집을 시작한 기준 개정이다. 재전송할 때도 같은 값을 사용한다.
    /// @param command 한 번 검토한 입력에 할당한 명령 ID이며 재전송 시 그대로 사용한다.
    /// @param edit 구역, 선택 ID, 작업, 변경 필드와 사용자 변경 사유다.
    /// @return 적용한 개정의 영수증이다. 저장 기준점은 별도의 save 호출에서 갱신한다.
    pub fn apply_desktop_physical_setup(
        &mut self,
        expected: Uuid,
        command: Uuid,
        edit: &Value,
    ) -> Result<MoveReceipt>
    {
        let mut input = physical_input(edit)?;
        input["expected_revision"] = json!(expected);
        input["command_id"] = json!(command);
        let digest = canonical_hash(&json!({
            "method": "physical.setup.apply",
            "context": {"project_id": self.id()},
            "input": input,
        }))?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let cad = StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: self.has_cad_work(),
        };
        let request = PublicRequest
        {
            epoch,
            key: command.to_string(),
            digest,
            command,
            expected,
            edit: PublicEdit::PhysicalSetup { input, cad },
        };
        let (receipt, _) = self.public_edit(request, now)?;
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use crate::HistoryRequest;

    /// @brief 두께와 시작 높이가 미정이고 기존 S11 출처가 있는 고정 입력을 읽는다.
    fn initial() -> Value
    {
        serde_json::from_slice(include_bytes!("../../tests/fixtures/initial.json")).unwrap()
    }

    /// @brief 단일 적층 레코드의 변경 사유와 검토 입력을 구성한다.
    fn stack_edit(nominal: &str, scope: &str) -> Value
    {
        json!({
            "section": "stack",
            "record_id": null,
            "operation": "set",
            "changes": {"nominal": nominal, "scope": scope},
            "reason": "기판 두께 검토",
        })
    }

    /// @brief 새 명령으로 현재 개정의 실행 취소 또는 다시 실행을 요청한다.
    fn history_request(expected_revision: Uuid) -> HistoryRequest
    {
        HistoryRequest
        {
            request_key: Uuid::new_v4(),
            command_id: Uuid::new_v4(),
            expected_revision,
        }
    }

    /// @brief 미정 두께는 합계와 차이에서 영으로 변환되지 않으며 검토만으로 개정이나 영수증을 만들지 않는다.
    #[test]
    fn stack_preview_preserves_missing_values_and_original_revision()
    {
        let folder = tempfile::tempdir().unwrap();
        let source = initial();
        let project = Project::create(&folder.path().join("기판 검토"), &source).unwrap();
        let initial_id = project.head();
        let before = project.desktop_physical_setup(initial_id, "stack", None, false).unwrap();
        assert_eq!(before["exists"], false);
        assert_eq!(before["fields"][0]["key"], "nominal");
        assert_eq!(before["fields"][0]["value"], "");
        assert_eq!(before["fields"][0]["original"]["status"], "missing");
        assert_eq!(before["stack_review"]["rows"][0]["thickness"], Value::Null);
        let edit = stack_edit("1.6", "base");
        let preview = project.preview_desktop_stack(initial_id, &edit["changes"], "기판 두께 검토").unwrap();
        assert_eq!(preview["fields"][0]["value"], "1.6");
        assert_eq!(preview["fields"][1]["value"], "base");
        assert_eq!(preview["source_refs"][0], "사용자 변경 사유: 기판 두께 검토");
        for field in ["base_si", "base_sum_si", "base_extent_si", "full_extent_si", "nominal_difference_si"]
        {
            assert_eq!(preview["stack_review"].get(field), Some(&Value::Null));
        }
        assert!(project.preview_desktop_stack(initial_id, &json!({"nominal": "-2"}), "음수 입력").is_err());
        assert!(project.preview_desktop_stack(initial_id, &edit["changes"], " ").is_err());
        assert!(project.desktop_physical_setup(initial_id, "stack", Some(Uuid::new_v4()), false).is_err());
        assert_eq!(project.desktop_physical_setup(initial_id, "stack", None, false).unwrap(), before);
        assert_eq!(project.read_revision(initial_id).unwrap(), source);
        assert_eq!(project.head(), initial_id);
        assert_eq!(project.saved_revision(), initial_id);
        assert_eq!(project.history_status().undo_count, 0);
        assert!(project.state.receipts.is_empty());
        assert!(project.state.epoch.is_none());
    }

    /// @brief 한 개정에만 적용한 뒤 저장·재열기·재전송·충돌·실행 취소·다시 실행을 확인한다.
    #[test]
    fn stack_edit_replays_after_save_and_retains_prior_result_on_undo()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("적층 왕복");
        let source = initial();
        let mut project = Project::create(&path, &source).unwrap();
        let initial_id = project.head();
        let command = Uuid::new_v4();
        let edit = stack_edit("1.6", "base");
        let preview = project.preview_desktop_stack(initial_id, &edit["changes"], "기판 두께 검토").unwrap();
        let applied = project.apply_desktop_physical_setup(initial_id, command, &edit).unwrap();
        assert_eq!(project.head(), applied.new_revision);
        assert_eq!(project.saved_revision(), initial_id);
        assert_eq!(project.history_status().undo_count, 1);
        let current = project.desktop_physical_setup(applied.new_revision, "stack", None, false).unwrap();
        assert_eq!(current["stack_review"], preview["stack_review"]);
        assert_eq!(current["fields"], preview["fields"]);
        assert_eq!(current["source_refs"], preview["source_refs"]);
        let edited = project.read_revision(applied.new_revision).unwrap();
        let key = physical_setup::KEY;
        assert_eq!(edited["extensions"][key]["stack"]["nominal"]["value_si"], 0.0016);
        assert_eq!(edited["stackup"], source["stackup"]);
        assert_eq!(edited["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
        project.save(applied.new_revision).unwrap();
        drop(project);

        let mut project = Project::open(&path).unwrap();
        assert_eq!(project.saved_revision(), applied.new_revision);
        assert_eq!(project.apply_desktop_physical_setup(initial_id, command, &edit).unwrap(), applied);
        assert!(project.apply_desktop_physical_setup(initial_id, command, &stack_edit("1.8", "base")).is_err());
        assert!(project.apply_desktop_physical_setup(initial_id, Uuid::new_v4(), &edit).is_err());
        assert!(project.desktop_physical_setup(initial_id, "stack", None, false).is_err());
        assert!(project.preview_desktop_stack(initial_id, &edit["changes"], "오래된 검토").is_err());
        assert_eq!(project.history_status().undo_count, 1);
        assert_eq!(project.head(), applied.new_revision);
        assert_eq!(project.read_revision(initial_id).unwrap(), source);
        let undone = project.undo(&history_request(applied.new_revision)).unwrap();
        assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], source["extensions"]);
        assert_eq!(project.saved_revision(), applied.new_revision);
        let redone = project.redo(&history_request(undone.new_revision)).unwrap();
        assert_eq!(project.read_revision(redone.new_revision).unwrap()["extensions"], edited["extensions"]);
        assert_eq!(project.read_revision(applied.new_revision).unwrap(), edited);
    }

    /// @brief 기본 층과 표면층의 실두께를 분리하고 선택한 범위에 대해서만 명목 차이를 계산한다.
    #[test]
    fn stack_review_distinguishes_base_and_surface_extent()
    {
        let folder = tempfile::tempdir().unwrap();
        let mut source = initial();
        source["stackup"][0]["z_min"]["value_si"] = json!(0.0);
        source["stackup"][0]["z_min"]["status"] = json!("user_entered");
        source["stackup"][0]["thickness"]["value_si"] = json!(0.000035);
        source["stackup"][0]["thickness"]["status"] = json!("user_entered");
        let mut project = Project::create(&folder.path().join("표면층 단면"), &source).unwrap();
        let surface = json!({
            "section": "surface",
            "record_id": null,
            "operation": "set",
            "changes": {"name": "상면 마스크", "thickness": "0.015", "offset": "0"},
            "reason": "표면층 검토",
        });
        let first = project.apply_desktop_physical_setup(project.head(), Uuid::new_v4(), &surface).unwrap();
        let revision = first.new_revision;
        let base = project.preview_desktop_stack(revision, &stack_edit("0.05", "base")["changes"], "기본").unwrap();
        let full = project.preview_desktop_stack(revision, &stack_edit("0.05", "with_surfaces")["changes"], "전체").unwrap();
        let section = &base["stack_review"];
        assert_eq!(section["rows"][0]["z_min"], 0.0);
        assert_eq!(section["rows"][0]["z_max"], 0.000035);
        assert_eq!(section["base_sum_si"], 0.000035);
        assert_eq!(section["base_extent_si"], 0.000035);
        assert!((section["full_extent_si"].as_f64().unwrap() - 0.000050).abs() < 1e-15);
        assert!((section["nominal_difference_si"].as_f64().unwrap() + 0.000015).abs() < 1e-15);
        assert!(full["stack_review"]["nominal_difference_si"].as_f64().unwrap().abs() < 1e-15);
        assert_eq!(project.head(), revision);
        assert_eq!(project.history_status().undo_count, 1);
    }

    /// @brief 개구와 표면층의 수량에 원본과 변경 사유를 구별할 고정 출처를 남긴다.
    fn surface_length(mm: f64) -> Value
    {
        json!({
            "dimension": "length",
            "display_unit": "mm",
            "status": "user_entered",
            "value_si": mm * 0.001,
            "source_refs": ["제조 원문"],
        })
    }

    /// @brief 표면 두께와 첫 개구 폭은 각각 별도 매개변수에 연결하고 둘째 개구의 Y는 미정으로 둔다.
    fn surface_source(id: Uuid) -> Value
    {
        let mut source = initial();
        let thickness = Uuid::from_u128(1701);
        let width = Uuid::from_u128(1702);
        for (key, name, mm) in [(thickness, "공급처 두께", 0.015), (width, "급전 개구 폭", 3.0)]
        {
            source["parameters"][key.to_string()] = json!({
                "id": key, "name": name, "quantity": surface_length(mm),
            });
        }
        let missing = source["stackup"][0]["z_min"].clone();
        source["extensions"][physical_setup::KEY] = json!({
            "schema": physical_setup::PROFILE,
            "stack": null,
            "active_scenario_id": null,
            "parts": [],
            "scenarios": [],
            "surfaces": [{
                "id": id, "name": "상면 원본", "kind": "solder_mask", "side": "top", "coverage": "board",
                "visible": true, "include_in_export": false, "include_in_em": false, "material_id": null,
                "offset": surface_length(0.0), "thickness": {"parameter_id": thickness},
                "x": missing, "y": missing, "width": missing, "height": missing,
                "openings": [
                    {"x": surface_length(1.0), "y": surface_length(2.0), "width": {"parameter_id": width}, "height": surface_length(4.0)},
                    {"x": surface_length(8.0), "y": missing, "width": surface_length(2.0), "height": surface_length(3.0)}
                ],
                "source_refs": ["표면층 원문"]
            }]
        });
        source
    }

    /// @brief 선택한 표면층의 지정 필드만 수정하는 데스크톱 명령을 구성한다.
    fn surface_edit(record: Option<Uuid>, changes: Value) -> Value
    {
        json!({
            "section": "surface",
            "record_id": record,
            "operation": "set",
            "changes": changes,
            "reason": "표면층 검토",
        })
    }

    /// @brief 배열 순서가 바뀌어도 편집 필드의 공개 키로 값을 확인한다.
    fn surface_value<'a>(view: &'a Value, key: &str) -> &'a Value
    {
        let field = view["fields"].as_array().unwrap().iter().find(|field| field["key"] == key).unwrap();
        &field["value"]
    }

    /// @brief 임시 후보와 게시한 표면층을 분리하고 저장·재전송·삭제·실행 취소로 원본을 대조한다.
    #[test]
    fn surface_creation_replays_after_save_and_removal_can_be_undone()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("하면 본드플라이");
        let mut source = initial();
        source["stackup"][0]["z_min"] = surface_length(0.0);
        source["stackup"][0]["thickness"] = surface_length(0.035);
        let material = Uuid::from_u128(1801);
        source["materials"] = json!([{
            "id": material, "name": "본드플라이 시험 재료", "source_refs": ["재료 원문"]
        }]);
        let mut project = Project::create(&path, &source).unwrap();
        let revision = project.head();
        let command = Uuid::new_v4();
        let edit = surface_edit(None, json!({
            "name": "하면 접착층", "kind": "bondply", "side": "bottom", "material_id": material,
            "thickness": "0.015", "supply_thickness": "0.02", "offset": "0.005",
            "coverage": "rectangle", "x": "0", "y": "1", "width": "30", "height": "20",
            "openings": "1 2 3 4\n8 - 2 3", "include_in_export": true
        }));
        let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
        assert_eq!(preview["exists"], true);
        assert!(preview["record_id"].is_string());
        assert_eq!(preview["records"]["surface"][0]["id"], preview["record_id"]);
        assert_eq!(surface_value(&preview, "material_id"), &json!(material));
        assert_eq!(surface_value(&preview, "openings"), "1 2 3 4\n8 - 2 3");
        assert_eq!(surface_value(&preview, "supply_thickness"), "0.02");
        let interval = &preview["stack_review"]["surfaces"][0]["interval_si"];
        assert!((interval[0].as_f64().unwrap() + 0.000020).abs() < 1e-15);
        assert!((interval[1].as_f64().unwrap() + 0.000005).abs() < 1e-15);
        assert_eq!(project.read_revision(revision).unwrap(), source);
        assert_eq!(project.head(), revision);
        assert!(project.state.receipts.is_empty());
        assert!(project.state.epoch.is_none());

        let receipt = project.apply_desktop_physical_setup(revision, command, &edit).unwrap();
        assert_eq!(receipt.changed_ids.len(), 1);
        let id = receipt.changed_ids[0];
        let applied = receipt.new_revision;
        assert_eq!(project.saved_revision(), revision);
        let selected = project.desktop_physical_setup(applied, "surface", Some(id), false).unwrap();
        assert_eq!(selected["record_id"], json!(id));
        assert_eq!(selected["fields"], preview["fields"]);
        assert_eq!(selected["source_refs"], preview["source_refs"]);
        assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
        let stored = project.read_revision(applied).unwrap();
        let row = &stored["extensions"][physical_setup::KEY]["surfaces"][0];
        assert_eq!(row["openings"][1]["y"]["status"], "missing");
        assert_eq!(row["openings"][1]["y"]["value_si"], Value::Null);
        assert_eq!(row["openings"][0]["x"]["source_refs"], json!(["사용자 변경 사유: 표면층 검토"]));
        assert_eq!(stored["materials"], source["materials"]);
        assert_eq!(stored["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
        project.save(applied).unwrap();
        drop(project);

        let mut project = Project::open(&path).unwrap();
        assert_eq!(project.apply_desktop_physical_setup(revision, command, &edit).unwrap(), receipt);
        assert_eq!(project.history_status().undo_count, 1);
        assert_eq!(project.desktop_physical_setup(applied, "surface", Some(id), false).unwrap(), selected);
        let mut remove = surface_edit(Some(id), json!({}));
        remove["operation"] = json!("remove");
        let preview = project.preview_desktop_physical_setup(applied, &remove).unwrap();
        assert_eq!(preview["exists"], false);
        assert_eq!(preview["record_id"], Value::Null);
        assert_eq!(preview["records"]["surface"], json!([]));
        assert_eq!(project.head(), applied);
        let removed = project.apply_desktop_physical_setup(applied, Uuid::new_v4(), &remove).unwrap();
        assert_eq!(removed.changed_ids, vec![id]);
        assert_eq!(project.saved_revision(), applied);
        assert!(project.desktop_physical_setup(removed.new_revision, "surface", Some(id), false).is_err());
        let undo = project.undo(&history_request(removed.new_revision)).unwrap();
        assert_eq!(project.read_revision(undo.new_revision).unwrap()["extensions"], stored["extensions"]);
        let redo = project.redo(&history_request(undo.new_revision)).unwrap();
        assert_eq!(project.read_revision(redo.new_revision).unwrap()["extensions"][physical_setup::KEY]["surfaces"], json!([]));
        assert_eq!(project.read_revision(applied).unwrap(), stored);
        assert_eq!(project.read_revision(revision).unwrap(), source);
    }

    /// @brief 개구 한 칸의 변경이 다른 개구와 매개변수 참조 또는 사용자 출처를 덮어쓰지 않는다.
    #[test]
    fn surface_edit_preserves_unchanged_opening_quantities_and_parameter_links()
    {
        let folder = tempfile::tempdir().unwrap();
        let id = Uuid::from_u128(1802);
        let source = surface_source(id);
        let mut project = Project::create(&folder.path().join("개구 원문"), &source).unwrap();
        let revision = project.head();
        let edit = surface_edit(Some(id), json!({
            "name": "급전 개구 수정", "thickness": "0.015", "openings": "1 2 3 5\n8 - 2 3"
        }));
        let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
        assert_eq!(preview["record_id"], json!(id));
        assert_eq!(surface_value(&preview, "openings"), "1 2 3 5\n8 - 2 3");
        assert_eq!(surface_value(&preview, "thickness"), "0.015");
        assert_eq!(project.read_revision(revision).unwrap(), source);
        let receipt = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).unwrap();
        assert_eq!(receipt.changed_ids, vec![id]);
        let updated = project.read_revision(receipt.new_revision).unwrap();
        let before = &source["extensions"][physical_setup::KEY]["surfaces"][0];
        let after = &updated["extensions"][physical_setup::KEY]["surfaces"][0];
        assert_eq!(after["id"], before["id"]);
        assert_eq!(after["thickness"], before["thickness"]);
        assert_eq!(after["openings"][1], before["openings"][1]);
        for key in ["x", "y", "width"]
        {
            assert_eq!(after["openings"][0][key], before["openings"][0][key]);
        }
        let height = &after["openings"][0]["height"];
        assert_eq!(height["value_si"], 0.005);
        assert_eq!(height["source_refs"], json!(["제조 원문", "사용자 변경 사유: 표면층 검토"]));
        assert_eq!(after["source_refs"], json!(["표면층 원문", "사용자 변경 사유: 표면층 검토"]));
        assert_eq!(updated["parameters"], source["parameters"]);
        assert_eq!(updated["stackup"], source["stackup"]);
        assert_eq!(updated["geometry"], source["geometry"]);
        assert_eq!(project.read_revision(revision).unwrap(), source);
    }

    /// @brief 다른 설계 누락과 구분해 지정한 표면층에 대한 차단 진단만 검사한다.
    fn surface_blocked(project: &Project, purpose: &str, field: &str, code: &str) -> bool
    {
        let problems = project.desktop_design_problems(purpose).unwrap();
        problems["diagnostics"].as_array().unwrap().iter().any(|row|
        {
            row["code"] == code && row["details"]["field_path"] == field
        })
    }

    /// @brief 표시만 수정할 때의 무효화 범위 및 STEP·EM 각 소비자의 독립적인 포함 상태를 대조한다.
    #[test]
    fn surface_visibility_export_and_em_are_independent()
    {
        let folder = tempfile::tempdir().unwrap();
        let id = Uuid::from_u128(1803);
        let mut source = surface_source(id);
        source["extensions"][physical_setup::KEY]["surfaces"][0]["kind"] = json!("ferrite");
        let mut project = Project::create(&folder.path().join("목적별 표면"), &source).unwrap();
        let revision = project.head();
        let field = format!("surface.{id}");
        let em = format!("{field}.include_in_em");
        assert!(surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
        assert!(!surface_blocked(&project, "step", &field, "E_GEOMETRY"));
        assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));

        let hide = surface_edit(Some(id), json!({"visible": false}));
        let hidden = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &hide).unwrap();
        assert_eq!(json!(hidden.invalidation_set), json!(["revision", "geometry"]));
        assert!(!surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
        let export = surface_edit(Some(id), json!({"include_in_export": true}));
        let exported = project.apply_desktop_physical_setup(hidden.new_revision, Uuid::new_v4(), &export).unwrap();
        assert!(exported.invalidation_set.as_ref().unwrap().iter().any(|scope| scope == "exports"));
        assert!(surface_blocked(&project, "step", &field, "E_GEOMETRY"));
        assert!(!surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
        let excluded = project.desktop_physical_setup(exported.new_revision, "surface", Some(id), false).unwrap();
        assert_eq!(excluded["em_status"][0]["reason"], "excluded_by_user");

        let enable = surface_edit(Some(id), json!({"include_in_em": true}));
        let preview = project.preview_desktop_physical_setup(exported.new_revision, &enable).unwrap();
        assert_eq!(preview["em_status"], json!([{"section":"surface", "id":id, "reason":"unsupported_in_profile"}]));
        assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
        let enabled = project.apply_desktop_physical_setup(exported.new_revision, Uuid::new_v4(), &enable).unwrap();
        assert!(enabled.invalidation_set.as_ref().unwrap().iter().any(|scope| scope == "physics"));
        assert!(surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
        assert_eq!(project.saved_revision(), revision);
        project.save(enabled.new_revision).unwrap();
        let stored = project.desktop_physical_setup(enabled.new_revision, "surface", Some(id), false).unwrap();
        assert_eq!(surface_value(&stored, "visible"), &json!(false));
        assert_eq!(surface_value(&stored, "include_in_export"), &json!(true));
        assert_eq!(surface_value(&stored, "include_in_em"), &json!(true));
        assert_eq!(stored["em_status"], preview["em_status"]);
        let undone = project.undo(&history_request(enabled.new_revision)).unwrap();
        assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
        assert!(surface_blocked(&project, "step", &field, "E_GEOMETRY"));
        assert_eq!(project.saved_revision(), enabled.new_revision);
        assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"],
            project.read_revision(exported.new_revision).unwrap()["extensions"]);
    }

    /// @brief 절삭과 제조 홀의 참조 각각에 대해 삭제를 거부하고 기존 ID를 유지하는 수정은 허용한다.
    #[test]
    fn surface_referenced_by_a_cutout_or_hole_cannot_be_removed()
    {
        let folder = tempfile::tempdir().unwrap();
        let id = Uuid::from_u128(1804);
        for hole in [false, true]
        {
            let mut source = surface_source(id);
            let mut feature = json!({
                "id": Uuid::from_u128(1805),
                "frame_id": source["board"]["frame_id"],
                "shape": {"kind":"circle", "center":[surface_length(12.0), surface_length(12.0)], "diameter":surface_length(0.8)},
                "name":"기판 관통부", "origin":null, "source_refs":["가공 원문"], "surface_cut_ids":[id]
            });
            if hole
            {
                let missing = source["stackup"][0]["z_min"].clone();
                feature["span"] = json!({"kind":"through_base_stackup"});
                feature["tool_diameter"] = missing.clone();
                feature["plating"] = json!({"state":"unplated","thickness":missing,"material_ref":null,"net_id":null,"pad_ids":[]});
                source["pcb"] = json!({
                    "schema":"rfad.pcb/0.1", "holes":[feature], "footprints":[], "artwork_layers":[],
                    "apertures":[], "keepouts":[], "imports":[]
                });
            }
            else
            {
                source["board"]["cutouts"] = json!([feature]);
            }
            let mut project = Project::create(&folder.path().join(format!("표면 참조 {hole}")), &source).unwrap();
            let revision = project.head();
            let mut remove = surface_edit(Some(id), json!({}));
            remove["operation"] = json!("remove");
            assert!(matches!(project.preview_desktop_physical_setup(revision, &remove), Err(Error::Schema(_))));
            assert!(matches!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &remove), Err(Error::Schema(_))));
            assert_eq!(project.head(), revision);
            assert_eq!(project.saved_revision(), revision);
            assert!(project.state.receipts.is_empty());
            assert_eq!(project.history_status().undo_count, 0);
            assert_eq!(project.read_revision(revision).unwrap(), source);

            let rename = surface_edit(Some(id), json!({"name":"참조 유지"}));
            let updated = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &rename).unwrap();
            assert_eq!(updated.changed_ids, vec![id]);
            let document = project.read_revision(updated.new_revision).unwrap();
            assert_eq!(document["board"], source["board"]);
            assert_eq!(document["pcb"], source["pcb"]);
            assert_eq!(document["extensions"][physical_setup::KEY]["surfaces"][0]["id"], json!(id));
        }
    }

    /// @brief 잘못된 재료·조건부 두께·개구·포함 플래그는 검토와 적용에서 모두 거부한다.
    #[test]
    fn surface_invalid_changes_leave_no_receipt_or_revision()
    {
        let folder = tempfile::tempdir().unwrap();
        let id = Uuid::from_u128(1806);
        let source = surface_source(id);
        let mut project = Project::create(&folder.path().join("표면 경계값"), &source).unwrap();
        let revision = project.head();
        let lines = (1..=8).map(|n| format!("{} 1 1 1", n * 2)).collect::<Vec<_>>().join("\n");
        let candidate = surface_edit(Some(id), json!({"openings": lines}));
        let preview = project.preview_desktop_physical_setup(revision, &candidate).unwrap();
        assert_eq!(surface_value(&preview, "openings"), &json!(lines));
        for changes in [
            json!({"material_id": Uuid::from_u128(1807)}),
            json!({"supply_thickness":"0.01"}),
            json!({"thickness":"0"}),
            json!({"offset":"-0.01"}),
            json!({"include_in_em":"false"}),
            json!({"openings":"1 2 3"}),
            json!({"openings":"1 2 -1 4"}),
            json!({"openings":"1 NaN 2 3"}),
            json!({"openings":format!("{lines}\n20 1 1 1")}),
        ]
        {
            let edit = surface_edit(Some(id), changes);
            assert!(project.preview_desktop_physical_setup(revision, &edit).is_err(), "{edit}");
            assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err(), "{edit}");
        }
        assert_eq!(project.head(), revision);
        assert_eq!(project.saved_revision(), revision);
        assert_eq!(project.history_status().undo_count, 0);
        assert!(project.state.receipts.is_empty());
        assert_eq!(project.read_revision(revision).unwrap(), source);
    }

    /// @brief 같은 이름의 두 설치 환경을 ID로 구분하고 미정 수량과 사용자 제외 상태를 남긴다.
    fn activation_source() -> Value
    {
        let mut document = initial();
        let first = Uuid::from_u128(101);
        let second = Uuid::from_u128(102);
        document["extensions"][physical_setup::KEY] = json!({
            "schema": physical_setup::PROFILE,
            "active_scenario_id": first,
            "stack": null,
            "surfaces": [],
            "parts": [],
            "scenarios": [
                {"id": first, "name": "설치 환경", "source_refs": ["설치 도면 A"]},
                {"id": second, "name": "설치 환경", "source_refs": ["설치 도면 B"]},
            ],
        });
        for (section, changes) in [
            ("surface", json!({"name": "공통 표면층", "offset": "0", "include_in_em": false})),
            ("part", json!({"name": "참고 상자", "scenario_id": first, "x": "1.25", "include_in_em": false})),
            ("part", json!({"name": "후보 상자", "scenario_id": second, "visible": false,
                "kind": "box", "include_in_export": true, "include_in_em": true})),
        ]
        {
            let input = json!({
                "section": section, "record_id": null, "operation": "set",
                "changes": changes, "reason": "시나리오별 원본 보존", "step_token": null,
            });
            let cad = StepAdmission
            {
                reviewed: None,
                worker: None,
                busy: false,
            };
            document = physical_setup::prepare(&document, &input, cad).unwrap().document;
        }
        document
    }

    /// @brief 비어 있는 선택값은 기준 PCB로 복귀하는 명시적 요청이다.
    fn activation_edit(selected: &str) -> Value
    {
        json!({
            "section": "activation",
            "record_id": null,
            "operation": "set",
            "changes": {"active_scenario_id": selected},
            "reason": "설치 환경의 영향 비교",
        })
    }

    /// @brief 후보 검토와 취소는 개정을 만들지 않으며 외부 물체의 제외 판정은 선택한 환경만 따른다.
    #[test]
    fn activation_preview_separates_selection_from_current_scenario()
    {
        let folder = tempfile::tempdir().unwrap();
        let source = activation_source();
        let project = Project::create(&folder.path().join("환경 선택"), &source).unwrap();
        let revision = project.head();
        let current = project.desktop_physical_setup(revision, "activation", None, false).unwrap();
        let setup = &source["extensions"][physical_setup::KEY];
        let choices = &current["fields"][0]["choices"];
        assert_eq!(current["fields"][0]["key"], "active_scenario_id");
        assert_eq!(choices[0], json!({"value": "", "label": "기준 PCB"}));
        assert_eq!(choices[1]["label"], choices[2]["label"]);
        assert_ne!(choices[1]["value"], choices[2]["value"]);
        assert_eq!(current["active_scenario_id"], choices[1]["value"]);
        assert_eq!(current["condition_status"], "project_conditions_unconfirmed");
        let surface = json!({"section": "surface", "id": setup["surfaces"][0]["id"], "reason": "excluded_by_user"});
        let part = |scenario: &Value|
        {
            setup["parts"].as_array().unwrap().iter().find(|row| &row["scenario_id"] == scenario).unwrap()["id"].clone()
        };
        assert_eq!(current["em_status"], json!([
            surface,
            {"section": "part", "id": part(&choices[1]["value"]), "reason": "excluded_by_user"},
        ]));
        let selected = project.desktop_scenario_selection(revision, Some(Uuid::from_u128(102))).unwrap();
        assert_eq!(selected["active_scenario_id"], choices[1]["value"]);
        assert_eq!(selected["selected_scenario_id"], choices[2]["value"]);
        assert_eq!(selected["parts"].as_array().unwrap().len(), 1);
        assert_eq!(selected["parts"][0]["name"], "후보 상자");
        assert_eq!(selected["parts"][0]["visible"], false);
        assert_eq!(selected["parts"][0]["include_in_export"], true);
        assert_eq!(selected["parts"][0]["include_in_em"], true);
        assert_eq!(selected["source_refs"], json!(["설치 도면 B"]));
        let pcb = project.desktop_scenario_selection(revision, None).unwrap();
        assert_eq!(pcb["parts"], json!([]));
        assert_eq!(pcb["em_status"], json!([surface]));
        assert!(project.desktop_scenario_selection(revision, Some(Uuid::new_v4())).is_err());
        let edit = activation_edit(choices[2]["value"].as_str().unwrap());
        let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
        assert_eq!(preview["active_scenario_id"], choices[2]["value"]);
        assert_eq!(preview["fields"][0]["value"], choices[2]["value"]);
        assert_eq!(preview["condition_status"], current["condition_status"]);
        assert_eq!(preview["em_status"], selected["em_status"]);
        assert_eq!(preview["em_status"], json!([
            surface,
            {"section": "part", "id": part(&choices[2]["value"]), "reason": "unsupported_in_profile"},
        ]));
        let board = project.preview_desktop_physical_setup(revision, &activation_edit("")).unwrap();
        assert_eq!(board.get("active_scenario_id"), Some(&Value::Null));
        assert_eq!(board["fields"][0]["value"], "");
        assert_eq!(board["em_status"], json!([surface]));
        assert_eq!(project.desktop_physical_setup(revision, "activation", None, false).unwrap(), current);
        assert_eq!(project.read_revision(revision).unwrap(), source);
        assert_eq!(project.head(), revision);
        assert_eq!(project.saved_revision(), revision);
        assert_eq!(project.history_status().undo_count, 0);
        assert!(project.state.receipts.is_empty());
        assert!(project.state.epoch.is_none());
    }

    /// @brief 현재 환경 재선택, 없는 ID, 목록 제거와 잘못된 선택값을 검토와 적용 양쪽에서 거절한다.
    #[test]
    fn activation_rejects_invalid_changes_without_revision()
    {
        let folder = tempfile::tempdir().unwrap();
        let source = activation_source();
        let mut project = Project::create(&folder.path().join("환경 오류"), &source).unwrap();
        let revision = project.head();
        let active = source["extensions"][physical_setup::KEY]["active_scenario_id"].as_str().unwrap();
        let mut remove = activation_edit("");
        remove["operation"] = json!("remove");
        remove["changes"] = json!({});
        let mut null_selection = activation_edit("");
        null_selection["changes"]["active_scenario_id"] = Value::Null;
        let mut wrong_record = activation_edit("");
        wrong_record["record_id"] = json!(active);
        let mut no_reason = activation_edit("");
        no_reason["reason"] = json!("  ");
        for edit in [
            activation_edit(active), activation_edit(&Uuid::new_v4().to_string()),
            remove, null_selection, wrong_record, no_reason,
        ]
        {
            assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
            assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err());
        }
        assert_eq!(project.head(), revision);
        assert_eq!(project.saved_revision(), revision);
        assert_eq!(project.history_status().undo_count, 0);
        assert_eq!(project.read_revision(revision).unwrap(), source);
    }

    /// @brief 기준 PCB로 저장하고 다시 연 뒤 같은 명령을 재전송하고 원래 환경과 해석 입력을 복원한다.
    #[test]
    fn activation_round_trip_preserves_saved_conditions_and_prior_results()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("활성 환경 왕복");
        let mut project = Project::create(&path, &activation_source()).unwrap();
        let settings = json!({
            "frequency_hz": {"start": 2.3e9, "stop": 2.5e9, "count": 31},
            "grid_mm": 1.0, "air_padding_mm": 20.0, "curve_tolerance_mm": 0.05,
            "max_timesteps": 12000, "end_criterion": 1e-5,
        });
        let condition = project.create_desktop_solver_condition(
            project.head(), Uuid::new_v4(), "전환 전 설치 조건", &settings,
        ).unwrap();
        let original = condition.new_revision;
        project.save(original).unwrap();
        let source = project.read_revision(original).unwrap();
        let key = physical_setup::KEY;
        let active = source["extensions"][key]["active_scenario_id"].as_str().unwrap();
        let before = project.desktop_saved_solver_conditions(original).unwrap();
        assert_eq!(before["saved"][0]["settings"], settings);
        assert_eq!(before["saved"][0]["design"], before["design"]);
        let history = project.history_status().undo_count;
        let edit = activation_edit("");
        let command = Uuid::new_v4();
        let preview = project.preview_desktop_physical_setup(original, &edit).unwrap();
        let receipt = project.apply_desktop_physical_setup(original, command, &edit).unwrap();
        let board = receipt.new_revision;
        assert_eq!(project.head(), board);
        assert_eq!(project.saved_revision(), original);
        assert_eq!(project.desktop_saved_solver_conditions(original).unwrap(), before);
        assert_eq!(project.desktop_physical_setup(board, "activation", None, false).unwrap()["em_status"], preview["em_status"]);
        assert!(project.preview_desktop_physical_setup(original, &edit).is_err());
        let mut expected = source["extensions"].clone();
        expected[key]["active_scenario_id"] = Value::Null;
        assert_eq!(project.read_revision(board).unwrap()["extensions"], expected);
        project.save(board).unwrap();
        drop(project);

        let mut project = Project::open(&path).unwrap();
        assert_eq!(project.saved_revision(), board);
        assert_eq!(project.apply_desktop_physical_setup(original, command, &edit).unwrap(), receipt);
        let restore = activation_edit(active);
        assert!(project.apply_desktop_physical_setup(original, command, &restore).is_err());
        assert!(project.apply_desktop_physical_setup(original, Uuid::new_v4(), &restore).is_err());
        assert_eq!(project.history_status().undo_count, history + 1);
        let after = project.desktop_saved_solver_conditions(board).unwrap();
        assert_eq!(after["design"]["installation_label"], "기판 단독");
        assert_ne!(after["design"]["installation_sha256"], before["design"]["installation_sha256"]);
        assert_eq!(after["design"]["ports_sha256"], before["design"]["ports_sha256"]);
        assert_eq!(after["saved"], before["saved"]);
        assert_eq!(project.read_revision(original).unwrap(), source);

        let activated = project.apply_desktop_physical_setup(board, Uuid::new_v4(), &restore).unwrap().new_revision;
        assert_eq!(project.saved_revision(), board);
        project.save(activated).unwrap();
        let restored = project.desktop_saved_solver_conditions(activated).unwrap();
        assert_eq!(restored["design"], before["design"]);
        assert_eq!(restored["saved"], before["saved"]);
        assert_eq!(project.read_revision(activated).unwrap()["extensions"], source["extensions"]);
        let undone = project.undo(&history_request(activated)).unwrap();
        assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], expected);
        let redone = project.redo(&history_request(undone.new_revision)).unwrap();
        assert_eq!(project.read_revision(redone.new_revision).unwrap()["extensions"], source["extensions"]);
        assert_eq!(project.saved_revision(), activated);
        assert_eq!(project.read_revision(original).unwrap(), source);
    }
}
