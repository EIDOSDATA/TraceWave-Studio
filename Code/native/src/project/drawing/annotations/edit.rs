//! @brief 도면 치수 설정을 편집 개정과 보존 명령에 연결한다.

use super::Settings;
use crate::history::{Edit, EditTarget};
use crate::project::{NativeCommand, PendingEdit, editable_archive_hash};
use crate::{Error, MoveReceipt, Project, Result, canonical_hash};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) const ANNOTATION_COMMAND: &str = "drawing.annotations.set";
pub(crate) const ANNOTATION_EXTENSION: &str = "rfad.drawing-annotations";
const PROFILE: &str = "rfad.drawing-annotations/0.1";

/// @brief 선택한 개정에 저장한 치수 설정을 읽는다.
pub(in crate::project) fn saved_recipe(document: &Value) -> &Value
{
    &document["extensions"][ANNOTATION_EXTENSION]["recipe"]
}

fn parse_recipe(recipe: &Value) -> Result<Option<Settings>>
{
    (!recipe.is_null()).then(|| Settings::parse(recipe)).transpose()
}

fn checked_recipe(document: &Value) -> Result<&Value>
{
    let Some(saved) = document["extensions"].get(ANNOTATION_EXTENSION) else
    {
        return Ok(&Value::Null);
    };
    if !saved.as_object().is_some_and(|fields| fields.len() == 2 && fields.contains_key("profile")
        && fields.get("recipe").is_some_and(Value::is_object))
    {
        return Err(Error::Schema("저장한 도면 치수의 형식이 유효하지 않습니다."));
    }
    if saved["profile"] != PROFILE
    {
        return Err(Error::Version("지원하지 않는 저장 도면 치수 버전입니다."));
    }
    Ok(&saved["recipe"])
}

fn replace_recipe(document: &mut Value, recipe: &Value) -> Result<()>
{
    let extensions = document["extensions"].as_object_mut().ok_or(Error::Schema("프로젝트 확장 객체가 필요합니다."))?;
    if recipe.is_null()
    {
        extensions.remove(ANNOTATION_EXTENSION);
    }
    else
    {
        extensions.insert(ANNOTATION_EXTENSION.to_owned(),json!({"profile":PROFILE,"recipe":recipe}));
    }
    Ok(())
}

/// @brief 보존 이력에서 치수 설정의 원명령과 역명령을 원문 그대로 구성한다.
pub(crate) fn archive_commands(before: &Value, after: &Value) -> Result<(Value,Value)>
{
    let old = checked_recipe(before)?;
    let new = checked_recipe(after)?;
    let mut projected = before.clone();
    replace_recipe(&mut projected,new)?;
    if parse_recipe(old)? == parse_recipe(new)? || editable_archive_hash(&projected)? != editable_archive_hash(after)?
    {
        return Err(Error::Integrity("도면 치수 설정의 전후 개정에 다른 편집이 있습니다."));
    }
    let command = |recipe: &Value| json!({"type":ANNOTATION_COMMAND,"payload":{"recipe":recipe}});
    Ok((command(new),command(old)))
}

impl Project
{
    /// @brief 데스크톱의 치수 설정을 공용 프로젝트 개정 기록자로 적용한다.
    pub fn apply_drawing_annotations(&mut self, expected: Uuid, command_id: Uuid, recipe: &Value) -> Result<MoveReceipt>
    {
        let request_key = Uuid::new_v5(&command_id,ANNOTATION_COMMAND.as_bytes());
        let request_hash = canonical_hash(&json!({"type":ANNOTATION_COMMAND,"expected_revision":expected,"recipe":recipe}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        self.commit_drawing_annotations(PendingEdit {request_key,request_hash,command_id,revision_id:Uuid::new_v4(),
            changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:None},expected,recipe)
    }

    /// @brief 치수 설정과 출력 무효화를 같은 개정과 이력에서 게시한다.
    pub(in crate::project) fn commit_drawing_annotations(&mut self, mut edit: PendingEdit, expected: Uuid,
        recipe: &Value) -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key,edit.command_id,expected,&edit.request_hash)?
        {
            return Ok(receipt);
        }
        let mut document = self.read_revision(expected)?;
        if parse_recipe(recipe)? == parse_recipe(checked_recipe(&document)?)?
        {
            return Err(Error::Conflict("현재 도면 치수 설정과 같습니다."));
        }
        replace_recipe(&mut document,recipe)?;
        let invalidation = vec!["revision".to_owned(),"exports".to_owned()];
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:Vec::new(),undo_changed_ids:None,undo_invalidation:invalidation.clone(),redo_invalidation:invalidation.clone(),
        }});
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::DrawingAnnotations);
        self.commit_edit(document,edit,history)
    }
}
