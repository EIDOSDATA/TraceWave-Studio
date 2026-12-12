//! @brief 저장 포트의 미정 입력과 사용 재료별 유효 대역을 같은 검사에서 판단한다.

use super::{Preflight, blocking_input, id, rows};
use crate::Result;
use serde_json::{Value, json};

impl Preflight<'_>
{
    /// @brief 선택 포트가 있는 경우에만 재료 위반의 원인인 급전 입력 경로를 덧붙인다.
    pub(super) fn ports(&mut self, geometries: &[&Value], bands: &[(&str, Option<(f64, f64)>)],
        selected_port: Option<&str>) -> Result<()>
    {
        let ports = rows(&self.document["ports"]);
        if ports.is_empty()
        {
            self.missing("E_PORT", "ports", "단일 급전 포트가 필요합니다.");
        }
        for port in ports
        {
            let prefix = format!("ports.{}", id(port));
            if let Some(excitation) = port.get("excitation_box")
            {
                for key in ["start", "stop"]
                {
                    self.coordinates(&excitation[key], &format!("{prefix}.excitation_box.{key}"), "E_PORT")?;
                }
            }
            else
            {
                self.missing("E_PORT", &format!("{prefix}.excitation_box"),
                    "실제 급전 시작/끝 좌표를 지정해야 합니다.");
            }
            self.required(&port["resistance"], "impedance", &format!("{prefix}.resistance"), "E_PORT")?;
            self.required_band(&port["validity_hz"], &prefix, "E_PORT")?;
            if ["positive_geometry_id", "reference_geometry_id"].iter()
                .any(|key| !geometries.iter().any(|row| row["id"] == port[*key]))
            {
                self.missing("E_PORT", &prefix, "포트의 두 도체를 EM 모델에 포함해야 합니다.");
            }
            if let Some((lower, upper)) = self.band(&port["validity_hz"])?
            {
                let selected = (selected_port == Some(id(port))).then_some(prefix.as_str());
                for &(identity, band) in bands
                {
                    if let Some((minimum, maximum)) = band
                    {
                        self.check_material_band(identity, lower < minimum, upper > maximum, selected);
                    }
                }
            }
        }
        Ok(())
    }

    /// @brief 하한과 상한을 모두 넘더라도 한 포트와 한 재료의 위반은 한 건으로 센다.
    fn check_material_band(&mut self, material: &str, below: bool, above: bool, selected: Option<&str>)
    {
        if !below && !above
        {
            return;
        }
        let path = format!("materials.{material}.validity_hz");
        let mut diagnostic = blocking_input("E_MATERIAL_RANGE", &path,
            "포트 검증 대역이 재료 모델의 유효 대역을 벗어납니다.");
        if let Some(prefix) = selected
        {
            let mut paths = vec![path];
            if below
            {
                paths.push(format!("{prefix}.validity_hz.min"));
            }
            if above
            {
                paths.push(format!("{prefix}.validity_hz.max"));
            }
            diagnostic["field_paths"] = json!(paths);
        }
        self.diagnostics.push(diagnostic);
    }
}
