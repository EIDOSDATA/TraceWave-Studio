//! @brief 게시된 CAD 표시 메시의 스냅샷, 파일과 원본 객체 대응을 검증한다.

use crate::project::read_limited;
use crate::{Error, Project, Result, canonical_hash};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

const MIB: u64 = 1024 * 1024;
pub(crate) const CAD_PROFILE: &str = "rfad.step.mechanical/0.1";

/// @brief 표시 몸체의 원본 객체, 레이어와 mm 삼각형이다.
#[derive(Debug, Deserialize, Eq, PartialEq)]
pub struct BodyIdentity
{
    pub id: Uuid,
    pub source_entity_ids: Vec<Uuid>,
    pub layer_id: Uuid,
    pub role: String,
}

/// @brief 검증한 표시 몸체의 정점과 색인이다.
#[derive(Debug, Deserialize)]
pub struct CadBody
{
    #[serde(flatten)]
    pub identity: BodyIdentity,
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
}

/// @brief 스냅샷 개정과 분리해 게시한 표시 전용 CAD 자료다.
#[derive(Debug)]
pub struct CadMesh
{
    pub revision_id: Uuid,
    pub run_id: Uuid,
    pub bodies: Vec<CadBody>,
}

impl Project
{
    /// @brief 공개 CAD manifest와 봉인 파일을 읽고 표시 몸체의 정점·식별자를 검증한다.
    pub fn read_cad_mesh(&self, manifest_path: &Path) -> Result<CadMesh>
    {
        let manifest: Value = serde_json::from_slice(&read_limited(manifest_path, MIB)?)?;
        self.decode_cad_mesh(&manifest)
    }

    pub(crate) fn decode_cad_mesh(&self, manifest: &Value) -> Result<CadMesh>
    {
        if manifest["schema"] != "rfad.cad-manifest/0.1"
            || manifest["status"] != "generated_unverified"
        {
            return Err(Error::Version("지원하지 않는 CAD 게시 형식입니다."));
        }
        let snapshot = &manifest["snapshot"];
        let project_id: Uuid = serde_json::from_value(snapshot["project_id"].clone())?;
        let revision_id = serde_json::from_value(snapshot["revision_id"].clone())?;
        let snapshot_id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        let run_id = serde_json::from_value(manifest["run_id"].clone())?;
        if project_id != self.id()
        {
            return Err(Error::Conflict("CAD 스냅샷이 다른 프로젝트에 속합니다."));
        }
        let document = self.read_revision(revision_id)?;
        let content_hash = canonical_hash(&document)?;
        if snapshot["content_hash"].as_str() != Some(content_hash.as_str())
        {
            return Err(Error::Integrity("CAD 스냅샷의 내용 해시가 저장 개정과 다릅니다."));
        }
        let mesh_ref = output_reference(manifest, "display_mesh", run_id, snapshot_id)?;
        let sidecar_ref = output_reference(manifest, "sidecar", run_id, snapshot_id)?;
        let sidecar: Value = serde_json::from_slice(&self.read_artifact_reference(sidecar_ref, MIB)?)?;
        if sidecar["schema"] != "rfad.step-sidecar/0.1"
            || sidecar["snapshot"] != *snapshot || sidecar["run_id"] != manifest["run_id"]
            || sidecar["profile"] != CAD_PROFILE || sidecar["projection_sha256"] != manifest["input_sha256"]
            || canonical_hash(&sidecar["source_semantics"])? != content_hash
        {
            return Err(Error::Integrity("CAD 부속 파일의 스냅샷 또는 출력 결합이 다릅니다."));
        }
        let mappings: Vec<BodyIdentity> = serde_json::from_value(sidecar["body_map"].clone())?;
        let raw = self.read_artifact_reference(mesh_ref, 64 * MIB)?;
        let bodies = validate_mesh_bytes(&raw, snapshot, run_id, mappings)?;
        Ok(CadMesh { revision_id, run_id, bodies })
    }
}

pub(crate) fn validate_mesh_bytes(raw: &[u8], snapshot: &Value, run_id: Uuid, mappings: Vec<BodyIdentity>) -> Result<Vec<CadBody>>
{
    let mesh: MeshFile = serde_json::from_slice(raw)?;
    if mesh.snapshot != *snapshot || mesh.run_id != run_id
        || mesh.unit != "mm" || mesh.purpose != "display_only"
        || mesh.linear_deflection_mm != 0.05 || mesh.angular_deflection_rad != 0.15
    {
        return Err(Error::Integrity("CAD 표시 메시의 단위 또는 스냅샷 결합이 다릅니다."));
    }
    validate_bodies(&mesh, mappings, raw.len() as u64)?;
    Ok(mesh.bodies)
}

#[derive(Deserialize)]
struct MeshFile
{
    schema: String,
    snapshot: Value,
    run_id: Uuid,
    unit: String,
    purpose: String,
    linear_deflection_mm: f64,
    angular_deflection_rad: f64,
    bodies: Vec<CadBody>,
}

fn output_reference<'a>(manifest: &'a Value, role: &str, run: Uuid, snapshot: Uuid) -> Result<&'a Value>
{
    let files = manifest["artifacts"].as_array()
        .ok_or(Error::Schema("CAD 게시 산출물 목록이 필요합니다."))?;
    let mut matching = files.iter().filter(|item| item["role"].as_str() == Some(role));
    let output = matching.next().ok_or(Error::Schema("등록된 CAD 산출물이 없습니다."))?;
    if matching.next().is_some()
        || output["run_id"].as_str() != Some(&run.to_string())
        || output["snapshot_id"].as_str() != Some(&snapshot.to_string())
        || output["profile_id"] != CAD_PROFILE || output["status"] != "generated_unverified"
    {
        return Err(Error::Integrity("CAD 산출물이 현재 실행이나 스냅샷에 속하지 않습니다."));
    }
    Ok(output)
}

fn validate_bodies(mesh: &MeshFile, mappings: Vec<BodyIdentity>, bytes: u64) -> Result<()>
{
    let (index_limit, byte_limit) = match mesh.schema.as_str()
    {
        "rfad.display-mesh/0.1" => (100_000, 16 * MIB),
        "rfad.display-mesh/0.2" => (1_000_000, 64 * MIB),
        _ => return Err(Error::Version("지원하지 않는 CAD 표시 메시 형식입니다.")),
    };
    if bytes > byte_limit || mesh.bodies.len() > 256
    {
        return Err(Error::Resource("CAD 표시 메시 크기가 상한을 초과했습니다."));
    }
    if mesh.bodies.is_empty() || mappings.len() != mesh.bodies.len()
    {
        return Err(Error::Integrity("CAD 표시 메시의 몸체와 원본 대응 목록이 다릅니다."));
    }
    let mut mappings: HashMap<_, _> = mappings.into_iter().map(|body| (body.id, body)).collect();
    let (mut vertices, mut triangles) = (0, 0);
    for body in &mesh.bodies
    {
        let identity = &body.identity;
        let sources: HashSet<_> = identity.source_entity_ids.iter().collect();
        if mappings.remove(&identity.id).as_ref() != Some(identity)
            || !matches!(identity.role.as_str(), "conductor" | "dielectric" | "surface" | "environment")
            || sources.is_empty() || sources.len() > 128 || sources.len() != identity.source_entity_ids.len()
        {
            return Err(Error::Integrity("CAD 표시 메시 원본 객체·레이어가 부속 파일과 다릅니다."));
        }
        vertices += body.vertices.len();
        triangles += body.triangles.len();
        if vertices > index_limit * 3 || triangles > index_limit
        {
            return Err(Error::Resource("CAD 표시 메시의 정점 또는 삼각형 수가 상한을 초과했습니다."));
        }
        if body.vertices.is_empty() || body.triangles.is_empty()
            || body.vertices.iter().flatten().any(|value| !value.is_finite() || value.abs() > 1_000_001.0)
            || body.triangles.iter().any(|indices| !non_degenerate(&body.vertices, *indices))
        {
            return Err(Error::Integrity("CAD 표시 메시의 좌표·삼각형이 유효하지 않습니다."));
        }
    }
    Ok(())
}

fn non_degenerate(vertices: &[[f64; 3]], [a, b, c]: [usize; 3]) -> bool
{
    let (Some(a), Some(b), Some(c)) = (vertices.get(a), vertices.get(b), vertices.get(c)) else
    {
        return false;
    };
    let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let v: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
    u[1] * v[2] != u[2] * v[1] || u[2] * v[0] != u[0] * v[2] || u[0] * v[1] != u[1] * v[0]
}
