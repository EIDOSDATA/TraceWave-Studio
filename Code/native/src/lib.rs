//! @brief 네이티브 클라이언트가 공유하는 프로젝트 편집과 저장 경계다.

mod archive;
mod canonical;
mod cadrun;
mod desktop_preferences;
mod catalog;
mod history;
mod inspection;
mod jobs;
mod mesh;
mod native_process;
mod pcb_scope;
mod pcb_selection;
mod physical_setup;
mod project;
mod protocol;
mod rf_reference;
mod runtime;
mod settings_lock;
mod solver;
mod translate;
mod workspace;

pub use canonical::{canonical_bytes, canonical_hash};
pub use archive::{build_project_archive, preview_project_archive, restore_project_archive, review_archive_for_restore, review_project_archive};
pub use catalog::{Catalog, build_pcb_catalog};
pub use history::{HistoryRequest, HistoryStatus};
pub use desktop_preferences::{DesktopDocking, DesktopPreferences, DesktopShortcuts};
pub use inspection::{BoardDrawing, Conductor, NetworkDataset, Reflection, ReflectionSample};
pub use mesh::{CadBody, CadMesh};
pub use project::{ComparisonPoint, ComparisonQuery, ComplexComparison, DesktopGradedAir, DesktopGridSettings, DesktopOutputRequest, DesktopPackageKind, DesktopPecPlane, DesktopSolverPlan, DesktopSolverPreparation,
    DesktopEditAuthority, DesktopRecoveredEdit, DesktopRecentProject, DesktopRecentStatus, DesktopRecoveryCandidate, DesktopRecoveryJob, DesktopRecoveryPreview, DesktopRecoveryWork, DesktopRequestSource,
    DesktopNameCheck, DesktopReferenceSource, DesktopRfSource, DesktopRuleInput, DesktopSolverAttempt, DesktopStepReview, DesktopStudyAction,
    DesktopStudyInput, DesktopStudyPlan, FieldQuery, PinnedResultQuery,
    LengthDisplayUnit, PreparedJobDiagnostics, PreparedPackageCopy, PreparedResultExport, PreparedSolverPreview, TargetAssessmentQuery,
    NetworkFileFormat, Project, RadiationObservable, RadiationPattern, RadiationSample, RadiationSurfacePoint,
    Revision, SelectedCsvColumns, SelectedMeasurementAttachment,
    SelectedNetworkFile, SelectedNetworkReview, SelectedPcbSources, SelectedTouchstone};
pub use protocol::{Session, Transport};
pub use rf_reference::evaluate_rf_reference;
pub use project::check_expression_baseline;
pub use project::InstallationComparison;
pub use runtime::{DesktopRuntimeCheck, DesktopRuntimePaths, native_cad_worker, native_openems};
pub use translate::{MoveReceipt, MoveRequest};

/// @brief 네이티브 코어에서 발생한 오류와 공개 계약에 대응하는 분류다.
#[derive(Debug, thiserror::Error)]
pub enum Error
{
    #[error("E_SCHEMA {0}")]
    Schema(&'static str),
    #[error("E_SCHEMA 템플릿을 적용하기 전에 차단 입력을 해결하십시오.")]
    TemplateBlocked(serde_json::Value),
    #[error("E_VERSION {0}")]
    Version(&'static str),
    #[error("E_CONFLICT {0}")]
    Conflict(&'static str),
    #[error("E_REFERENCE {0}")]
    Reference(&'static str),
    #[error("E_RESOURCE {0}")]
    Resource(&'static str),
    #[error("E_UNIT {0}")]
    Unit(&'static str),
    #[error("E_NUMERIC {0}")]
    Numeric(&'static str),
    #[error("E_GEOMETRY {0}")]
    Geometry(&'static str),
    #[error("E_PORT {0}")]
    Port(&'static str),
    #[error("E_CONNECTIVITY {0}")]
    Connectivity(&'static str),
    #[error("E_MATERIAL_UNKNOWN {0}")]
    MaterialUnknown(&'static str),
    #[error("E_MATERIAL_RANGE {0}")]
    MaterialRange(&'static str),
    #[error("E_SOLVER {0}")]
    Solver(&'static str),
    #[error("E_MISSING_ARTIFACT {0}")]
    MissingArtifact(&'static str),
    #[error("E_NOT_FOUND {0}")]
    NotFound(&'static str),
    #[error("E_CANCELLED {0}")]
    Cancelled(&'static str),
    #[error("E_UNSUPPORTED {0}")]
    Unsupported(&'static str),
    #[error("E_IDEMPOTENCY_CONFLICT {0}")]
    IdempotencyConflict(&'static str),
    #[error("E_IDEMPOTENCY_EXPIRED {0}")]
    IdempotencyExpired(&'static str),
    #[error("E_HASH {0}")]
    Integrity(&'static str),
    #[error("E_IO {0}")]
    Io(#[from] std::io::Error),
    #[error("E_SCHEMA {0}")]
    Json(#[from] serde_json::Error),
    #[error("{cause}")]
    FieldContext { cause: Box<Error>, path: &'static str },
    #[error("{code} {message}")]
    Diagnostic { code: &'static str, message: &'static str, details: serde_json::Value },
}

impl Error
{
    /// @brief 공개 진단에서 원래 입력 필드 위치를 보존한다.
    pub(crate) fn at_field(self, path: &'static str) -> Self
    {
        Self::FieldContext { cause: Box::new(self), path }
    }

    /// @brief 개체별 검증 실패가 가리키는 원래 경로를 공개한다.
    pub(crate) fn at_path(code: &'static str, message: &'static str, path: &str) -> Self
    {
        Self::Diagnostic { code, message, details: serde_json::json!({"field_path": path}) }
    }
}

/// @brief 프로젝트 코어 함수의 결과 형식이다.
pub type Result<T> = std::result::Result<T, Error>;
