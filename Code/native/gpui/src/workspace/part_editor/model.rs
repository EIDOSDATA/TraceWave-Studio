//! @brief 저장된 물체의 위치와 포함 조건만 다루고 검토한 개정과 명령을 보존한다.

use serde_json::{Map, Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result, native_cad_worker};
use uuid::Uuid;

pub(super) const POSE: [(&str, &str); 4] = [
    ("x", "X (mm)"), ("y", "Y (mm)"), ("z", "Z (mm)"), ("yaw", "Z축 회전 (°)"),
];
pub(super) const FLAGS: [(&str, &str); 3] = [
    ("visible", "3D 표시"), ("include_in_export", "STEP 출력 포함"), ("include_in_em", "해석 포함"),
];

/// @brief 수량의 미정 문자열과 독립된 포함값을 구분한다.
#[derive(PartialEq, Clone, Default)]
pub(super) struct Fields
{
    pub pose: [String; 4],
    pub flags: [bool; 3],
    pub reason: String,
}

/// @brief 프로젝트에 물체가 없으면 신규 물체를 가정하지 않는다.
pub(super) struct Source
{
    pub revision: Uuid,
    pub id: Option<Uuid>,
    pub report: Value,
    pub fields: Fields,
}

/// @brief 검토한 요청과 명령 ID를 그대로 재사용한다.
pub(super) struct Review
{
    revision: Uuid,
    pub(super) command: Uuid,
    request: Value,
    pub fields: Fields,
    pub report: Value,
}

/// @brief 저장 개정의 목록을 원래 순서로 유지한다.
pub(super) fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

/// @brief 물리 구성 조회 응답에서 해당 필드의 값과 출처를 찾는다.
pub(super) fn field<'a>(report: &'a Value, key: &str) -> &'a Value
{
    rows(&report["fields"]).iter().find(|row| row["key"] == key).unwrap_or(&Value::Null)
}

/// @brief 설치 시나리오의 활성 여부를 검사한 뒤 해석기의 제외 사유를 구분한다.
pub(super) fn em_status(report: &Value) -> &'static str
{
    let scenario = &field(report, "scenario_id")["value"];
    if !scenario.is_string() || *scenario != report["active_scenario_id"]
    {
        return "비활성 시나리오 · 현재 해석에서 제외";
    }
    let excluded = rows(&report["em_status"]).iter()
        .find(|row| row["section"] == "part" && row["id"] == report["record_id"]);
    match excluded.and_then(|row| row["reason"].as_str())
    {
        Some("excluded_by_user") => "사용자 설정으로 해석 제외",
        Some("unsupported_in_profile") => "해석 포함 요청 · 현재 해석기에서 지원하지 않는 물체",
        Some(_) => "해석 제외 사유 확인 필요",
        None => "해석 포함 요청 · 해석 전 물성과 접촉 조건 확인 필요",
    }
}

impl Fields
{
    /// @brief 코어가 거절한 배치 입력에서 빈칸과 미정 기호를 제외하고 첫 오류를 가리킨다.
    pub(super) fn invalid_pose(&self) -> Option<usize>
    {
        self.pose.iter().position(|raw|
        {
            let trimmed = raw.trim();
            !trimmed.is_empty() && raw != "-" && !trimmed.parse::<f64>().is_ok_and(f64::is_finite)
        })
    }

    /// @brief 필드가 누락되면 0 또는 꺼짐으로 표시하지 않고 조회를 중단한다.
    pub(super) fn read(report: &Value) -> Result<Self>
    {
        let mut fields = Self::default();
        for (value, (key, _)) in fields.pose.iter_mut().zip(POSE)
        {
            *value = field(report, key)["value"].as_str()
                .ok_or(Error::Schema("외부 물체의 배치 수량이 없습니다."))?.to_owned();
        }
        for (value, (key, _)) in fields.flags.iter_mut().zip(FLAGS)
        {
            *value = field(report, key)["value"].as_bool()
                .ok_or(Error::Schema("외부 물체의 표시 또는 포함 설정이 없습니다."))?;
        }
        Ok(fields)
    }

    /// @brief 원문에 있던 출처와 매개변수를 보존하기 위해 바뀐 필드만 보낸다.
    fn changes(&self, original: &Self) -> Result<Value>
    {
        let mut changes = Map::new();
        for (index, (key, _)) in POSE.iter().enumerate()
        {
            if self.pose[index] != original.pose[index]
            {
                changes.insert((*key).to_owned(), json!(self.pose[index]));
            }
        }
        for (index, (key, _)) in FLAGS.iter().enumerate()
        {
            if self.flags[index] != original.flags[index]
            {
                changes.insert((*key).to_owned(), json!(self.flags[index]));
            }
        }
        if changes.is_empty()
        {
            return Err(Error::Conflict("위치, 회전 또는 포함 설정을 변경한 뒤 검토하십시오."));
        }
        if self.reason.trim().is_empty()
        {
            return Err(Error::Schema("외부 물체의 변경 사유를 입력하십시오."));
        }
        Ok(Value::Object(changes))
    }
}

impl Source
{
    /// @brief 지정한 물체가 없으면 첫 번째 저장 물체를 조회한다.
    pub(super) fn open(project: &Project, id: Option<Uuid>) -> Result<Self>
    {
        let revision = project.saved_revision();
        let worker = native_cad_worker().is_some_and(|path| path.is_file());
        let report = project.desktop_physical_setup(revision, "part", id, worker)?;
        if id.is_none() && let Some(first) = rows(&report["records"]["part"]).first()
        {
            let first = first["id"].as_str().and_then(|s| s.parse().ok())
                .ok_or(Error::Schema("저장한 외부 물체의 ID를 확인하십시오."))?;
            return Self::open(project, Some(first));
        }
        let fields = Fields::read(&report)?;
        Ok(Self
        {
            revision,
            id,
            report,
            fields,
        })
    }

    /// @brief 변경을 실제로 적용하기 전에 봉인 원본과 대상 물체가 같은지 확인한다.
    pub(super) fn review(&self, project: &Project, fields: Fields) -> Result<Review>
    {
        let id = self.id.ok_or(Error::Conflict("수정할 기존 외부 물체를 선택하십시오."))?;
        let changes = fields.changes(&self.fields)?;
        let request = json!({
            "section": "part", "operation": "set", "record_id": id,
            "changes": changes, "reason": fields.reason,
        });
        let report = project.preview_desktop_physical_setup(self.revision, &request)?;
        if report["step"] != self.report["step"] || report["record_id"] != json!(id)
        {
            return Err(Error::Integrity("검토 대상의 외부 물체나 STEP 원본이 변경되었습니다."));
        }
        Ok(Review
        {
            revision: self.revision,
            command: Uuid::new_v4(),
            request,
            fields,
            report,
        })
    }
}

impl Review
{
    /// @brief 입력·개정·명령이 같은 요청에만 일회 적용과 재전송을 허용한다.
    pub(super) fn apply(&self, project: &mut Project, fields: &Fields) -> Result<MoveReceipt>
    {
        if *fields != self.fields
        {
            return Err(Error::Conflict("외부 물체의 변경 내용을 다시 검토하십시오."));
        }
        project.apply_desktop_physical_setup(self.revision, self.command, &self.request)
    }
}
