//! @brief 표시 시점과 저장 경로 응답 시점의 자료, 세대와 관측 범위를 대조한다.

use super::ExportKind;
use crate::result_view::{ResultView, Tab, array, workbench::same_result};
use serde_json::{Value, json};
use uuid::Uuid;

type Markers = ([usize; 2], Vec<u64>);

#[derive(Clone)]
pub(super) struct Selection
{
    pub(super) kind: ExportKind,
    generation: Uuid,
    identity: Value,
    markers: Option<Markers>,
}

impl Selection
{
    /// @brief 경로 대화상자가 열린 동안에도 원본 전체 대신 식별에 필요한 값만 보관한다.
    pub(super) fn new(view: &ResultView, kind: ExportKind) -> Self
    {
        let detail = view.displayed_detail();
        Self
        {
            kind,
            generation: view.export.generation,
            identity: json!({"source": detail["source"], "pin": detail["pin"]}),
            markers: match kind
            {
                ExportKind::FixedMarkers => view.network.marker_selection(),
                _ => None,
            },
        }
    }

    fn accepts(&self, generation: Uuid, detail: &Value, tab: Tab, markers: Option<Markers>) -> bool
    {
        if self.generation != generation || !same_result(&self.identity, detail)
        {
            return false;
        }
        match self.kind
        {
            ExportKind::Network(format) => tab == Tab::Network
                && array(&detail["available_exports"]).iter().any(|available| available == format),
            ExportKind::FixedMarkers => tab == Tab::Network && self.markers.is_some() && self.markers == markers,
            ExportKind::Radiation { .. } => tab == Tab::Polarization,
        }
    }

    /// @brief 비교에서 연 원본에는 예비 선택의 고정 마커를 적용하지 않는다.
    pub(super) fn current(&self, view: &ResultView) -> bool
    {
        let markers = match self.kind
        {
            ExportKind::FixedMarkers if view.visit.is_none() => view.network.marker_selection(),
            _ => None,
        };
        if !self.accepts(view.export.generation, view.displayed_detail(), view.tab, markers)
        {
            return false;
        }
        match self.kind
        {
            ExportKind::Radiation { frequency, theta } =>
            {
                view.frequency == frequency && view.radiation.theta() == theta && view.radiation.current(view)
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    fn request(kind: ExportKind) -> Selection
    {
        Selection
        {
            kind,
            generation: Uuid::new_v4(),
            identity: json!({"source":{"artifact_id":"B"}, "pin":{"identity_hash":"revision","dataset_sha256":"same"},
                "available_exports":["csv"]}),
            markers: None,
        }
    }

    /// @brief 같은 이름과 자료 지문이어도 다른 개정이나 다시 연 화면에 늦은 응답을 전달하지 않는다.
    #[test]
    fn delayed_path_requires_the_same_generation_source_pin_tab_and_format()
    {
        let selection = request(ExportKind::Network("csv"));
        let id = selection.generation;
        let saved = &selection.identity;
        assert!(selection.accepts(id, saved, Tab::Network, None));
        assert!(!selection.accepts(Uuid::new_v4(), saved, Tab::Network, None));
        assert!(!selection.accepts(id, saved, Tab::Compare, None));
        for key in ["/source/artifact_id", "/pin/identity_hash", "/pin/dataset_sha256", "/available_exports/0"]
        {
            let mut changed = saved.clone();
            *changed.pointer_mut(key).unwrap() = json!("other");
            assert!(!selection.accepts(id, &changed, Tab::Network, None));
        }
    }

    /// @brief 다른 채널이나 일부만 남은 주파수 목록으로 이전 마커 파일을 저장하지 않는다.
    #[test]
    fn delayed_marker_export_requires_exact_channel_and_frequencies()
    {
        let mut selection = request(ExportKind::FixedMarkers);
        selection.markers = Some(([0, 1], vec![1, 2]));
        let accepts = |markers| selection.accepts(selection.generation, &selection.identity, Tab::Network, markers);
        assert!(accepts(selection.markers.clone()));
        assert!(!accepts(None));
        assert!(!accepts(Some(([1, 0], vec![1, 2]))));
        assert!(!accepts(Some(([0, 1], vec![1]))));
    }
}
