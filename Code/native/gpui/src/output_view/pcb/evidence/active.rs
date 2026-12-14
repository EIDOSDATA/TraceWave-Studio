//! @brief 현재 미리보기의 원본과 교환 대상을 보존 출력이나 전층 포함 조건과 구분한다.

use super::*;

impl OutputView
{
    /// @brief 이름·공통 원점은 원본을 따르며 제조 역할과 극성은 실제 Job 명세에서 가져온다.
    pub(super) fn display_basis(&self) -> Option<Div>
    {
        let meta = &self.preview["pcb_preview"];
        let id = uuid(&meta["view_layer_id"])?;
        let mut layers = rows(&meta["layers"]).iter().filter(|row| uuid(&row["id"]) == Some(id));
        let row = layers.next()?;
        if layers.next().is_some() || row["selected"] != true
        {
            return None;
        }
        let name = row["name"].as_str().unwrap_or("이름 미기록");
        let mut panel = div().min_w_0().flex().flex_col().gap_1().p_2()
            .bg(rgb(0xf0f5fc)).border_l_2().border_color(rgb(0x1464ce))
            .child(label("pcb-current-layer", format!("표시 층 · {name}")).text_color(rgb(0x133d72)));
        if self.pcb.tab == Tab::KiCad
        {
            let target = row["target_label"].as_str()?;
            return Some(panel.child(label("pcb-current-target", format!("KiCad · {target}"))));
        }
        let Some(pair) = navigation::reviewed(&self.preview).into_iter().find(|pair| pair.layer == id) else
        {
            return Some(panel.child(label("pcb-current-unavailable", "제조 파일 대응 미확정".to_owned())));
        };
        let file = &self.preview["desktop_cam"]["job"]["FilesAttributes"][pair.file_index];
        let (function, polarity) = cam::cam_file_attributes(file);
        panel = panel.child(label("pcb-current-target", pair.path))
            .child(label("pcb-current-purpose", format!("{function} · {polarity}")))
            .child(label("pcb-current-scope", "출력 대상 · 검토한 전층".to_owned()));
        Some(panel)
    }
}
