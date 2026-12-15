//! @brief 선택한 원본에서 확인한 기록과 분석에 더 필요한 조건을 구별한다.

use super::conditions::recorded;
use serde_json::Value;

/// @brief 표시 순서와 독립적으로 필요한 근거를 고른다.
#[derive(Clone, Copy)]
pub(super) enum Topic
{
    Uwb,
    NfcRfid,
    Mimo,
    Array,
    Spatial,
}

pub(super) struct Evidence
{
    pub(super) source: String,
    pub(super) views: String,
    pub(super) gap: String,
}

impl Topic
{
    /// @brief 현재 조건 보고서만 사용하고 이전 원본의 조회 가능 여부와 개정을 이어받지 않는다.
    pub(super) fn evidence(self, report: &Value) -> Option<Evidence>
    {
        let origin = match report["source_document_role"].as_str()?
        {
            "library_anchor" => "등록 자료",
            "calculation_snapshot" => "실행 자료",
            "study_baseline" => "연구 기준",
            _ => return None,
        };
        let revision = report["lookup_revision"].as_str()?;
        let revision = revision.get(..8).unwrap_or(revision);
        let kind = report["parameter_kind"].as_str()?;
        let ports = report["port_ids"].as_array()?.len();
        let samples = report["sample_count"].as_u64()?;
        let invalid = report["invalid_value_count"].as_u64()?;
        if revision.is_empty() || kind.is_empty() || ports == 0 || samples == 0
        {
            return None;
        }
        let radiation = recorded(&report["views"]["radiation"]);
        let fields = recorded(&report["views"]["field"]);
        let source = format!("{origin} {revision} · {kind} {ports}포트 · 주파수 {samples}개");
        let views = format!("방사 조회 {radiation} · 내부 필드 조회 {fields}");
        let gap = match self
        {
            Self::Uwb if ports < 2 => "단일 포트 자료로는 송수신 전달 지연을 확인할 수 없습니다.",
            Self::Uwb if samples < 2 => "주파수 한 점으로는 광대역 전달 응답을 확인할 수 없습니다.",
            Self::Uwb => "송수신 포트의 대응 관계와 시간 기준을 확인하세요.",
            Self::NfcRfid => "포트 기준 임피던스와 코일 부하·칩 임피던스를 구별하세요.",
            Self::Mimo if ports < 2 => "단일 포트 자료에는 포트 간 결합 정보가 없습니다.",
            Self::Mimo if kind != "S" => "전체 S 행렬과 각 포트의 복소 방사 패턴을 확인하세요.",
            Self::Mimo if invalid != 0 => "유효하지 않은 S 행렬값이 있습니다. 해당 주파수와 포트를 확인하세요.",
            Self::Mimo if report["views"]["radiation"] == false =>
            {
                "이 자료에서는 포트별 복소 방사 패턴을 조회할 수 없습니다."
            }
            Self::Mimo => "모든 포트에 같은 좌표계의 복소 방사 패턴이 있는지 확인하세요.",
            Self::Array => "포트 수만으로 소자 배치와 여기 위상을 알 수 없습니다.",
            Self::Spatial => "공간 형상과 재료를 반영한 모델인지 별도로 확인하세요.",
        };
        Some(Evidence { source, views, gap: format!("추가 확인 · {gap}") })
    }
}
