//! @brief 선택 표본·계산 당시의 원문·현재 설계의 관계와 편파 규약을 보여 준다.

use super::{RadiationView, ResultView, array, status};
use crate::result_view::{power, source_conditions};
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

impl RadiationView
{
    /// @brief 결과 목록을 바꾼 후 이전 실행의 값을 남기지 않고 유효한 표의 조건만 표시한다.
    pub(in crate::result_view) fn properties(&self, view: &ResultView) -> Div
    {
        let panel = div().min_w_0().flex().flex_col().gap_2().child(
            source_conditions("polarization", &view.detail, view.source_identity(), power::reference(&view.detail["descriptor"]))
                .w_full().border_0().bg(rgb(0xffffff)));
        if !self.current(view)
        {
            return panel;
        }
        let page = &self.page;
        let reference = page["source_refs"][0]["sha256"].as_str().unwrap_or("미기록");
        let frequency = page["frequency_hz"][view.frequency].as_f64().unwrap_or_default() / 1e9;
        let theta = page["theta_deg"][0].as_f64().unwrap_or_default();
        let phi = page["phi_deg"][self.selected_phi].as_f64().unwrap_or_default();
        let count = array(&page["phi_deg"]).len();
        panel.child(div().min_w_0().flex().flex_col().p_2().gap_2()
            .child(status("radiation-selected-direction", format!("{frequency:.9} GHz · θ {theta}° · φ {phi}°")))
            .child(status("radiation-source-scope", format!("표본 복사 1개 · CSV는 같은 θ의 φ {count}개")))
            .child(status("radiation-source-digest", format!("NF2FF SHA-256 {reference}")))
            .child(status("radiation-source-policy",
                "Eθ·Eφ는 직접 기록한 복소 성분입니다. RHCP·LHCP와 축비는 이 성분에서 계산합니다.".to_owned())))
    }

    /// @brief 계산 개정의 스냅샷과 편파의 위상 규약을 열어 표시용 보간과 구분한다.
    pub(super) fn origin(&self) -> Stateful<Div>
    {
        let source = &self.page["source"];
        let snapshot = &self.page["snapshot"];
        let convention = &self.page["polarization_convention"];
        let data = [
            ("run", "완료 실행", &source["artifact_id"]),
            ("revision", "입력 개정", &snapshot["revision_id"]),
            ("snapshot", "스냅샷", &snapshot["snapshot_id"]),
            ("unit", "전계 단위", &self.page["electric_field_unit"]),
            ("basis", "구면 좌표", &convention["spherical_basis"]),
            ("phasor", "시간 규약", &convention["phasor"]),
            ("rhcp", "RHCP", &convention["rh_formula"]),
            ("lhcp", "LHCP", &convention["lh_formula"]),
            ("interpolation", "수치 보간", &self.page["interpolation"]),
        ];
        div().id("radiation-original-record").accessibility_id("radiation-original-record")
            .role(Role::Group).aria_label("계산 원본과 편파 규약").bg(rgb(0xf5f8fc))
            .min_w_0().flex().flex_col().gap_1().p_2()
            .children(data.into_iter().map(|(id, title, value)|
            {
                let text = match (id, value.as_str())
                {
                    ("unit", Some("V*s/m")) => "V·s·m⁻¹",
                    ("unit", Some("A*s/m")) => "A·s·m⁻¹",
                    (_, Some(value)) => value,
                    _ => "미기록",
                };
                status(format!("radiation-record-{id}"), format!("{title} · {text}"))
            }))
    }
}
