//! @brief 실제 조회와 같은 행 분할, 비균일 좌표, 단면 끝점과 결측 표본을 검증한다.

use super::{PlaneImage, geometry::edges, navigation::marker_index, properties::region, samples::{Peak, Region}};
use gpui::{Bounds, point, px, size};
use serde_json::{Value, json};

/// @brief 전체 단면을 명시적으로 선택한 경우에도 기존 행과 표본 번호를 유지한다.
fn read(u: &[f64], v: &[f64], change: impl FnMut(&mut Value)) -> Result<PlaneImage, String>
{
    read_region(u, v, Region::full(u.len(), v.len()), change)
}

/// @brief 고정한 모니터의 원문 표본 번호를 크기로 사용해 실제 조회의 부분 응답을 재현한다.
fn read_region(u: &[f64], v: &[f64], region: Region, mut change: impl FnMut(&mut Value)) -> Result<PlaneImage, String>
{
    let monitor = json!({"monitor_id":"probe_magnetic","unit":"A*s/m","frequency_hz":[2.5e9],
        "source_ref":{"uri":"excitation-1/pcb_probe_H.h5","sha256":"original"}});
    let component = json!({"component":"z","coordinates_mm":{"x":u,"y":v,"z":[1.5]}});
    PlaneImage::read(&monitor, &component, 2, 0, region, |selection|
    {
        let roi = &selection["roi"];
        let left = roi["u_start"].as_u64().unwrap() as usize;
        let columns = roi["u_count"].as_u64().unwrap() as usize;
        let start = roi["v_start"].as_u64().unwrap() as usize;
        let rows = roi["v_count"].as_u64().unwrap() as usize;
        assert!(columns * rows <= 1024);
        let magnitudes: Vec<Vec<_>> = (start..start + rows).map(|row|
        {
            (left..left + columns).map(|column| (1 + row * u.len() + column) as f64).collect()
        }).collect();
        let values: Vec<Vec<_>> = magnitudes.iter().map(|row|
        {
            row.iter().map(|value| [*value, 0.]).collect()
        }).collect();
        let mut page = json!({
            "selection":selection, "source_ref":monitor["source_ref"], "frequency_hz":2.5e9, "unit":"A*s/m",
            "u_axis":"x", "v_axis":"y", "normal_position_mm":1.5,
            "u_indices":(left..left + columns).collect::<Vec<_>>(), "v_indices":(start..start + rows).collect::<Vec<_>>(),
            "u_coordinates_mm":&u[left..left + columns], "v_coordinates_mm":&v[start..start + rows],
            "magnitude":magnitudes, "values_ri":values, "phase_deg":vec![vec![0.;columns];rows],
            "state":vec![vec!["valid";columns];rows],
        });
        change(&mut page);
        Ok(page)
    })
}

/// @brief 첫 조회는 각 축의 최대 32칸이며 작은 축에는 없는 좌표를 덧붙이지 않는다.
#[test]
fn initial_region_only_reads_the_first_window()
{
    assert_eq!(Region::initial(3, 41), Region::full(3, 32));
    assert_eq!(Region::initial(42, 4), Region::full(32, 4));
    let axis: Vec<_> = (0..49).map(f64::from).collect();
    let mut pages = 0;
    let image = read_region(&axis, &axis, Region::initial(49, 49), |page|
    {
        pages += 1;
        assert_eq!(page["selection"]["roi"], json!({"u_start":0,"u_count":32,"v_start":0,"v_count":32}));
        assert_eq!(page["selection"]["stride"], 1);
    }).unwrap();
    assert_eq!(pages, 1);
    assert_eq!(image.dimensions, [49, 49]);
    assert_eq!(image.samples.len(), 1024);
    assert_eq!(image.peak, Some(Peak { index: 1023, magnitude: 1551. }));
}

/// @brief 비균일 격자에서 한 행만 선택해도 바깥 이웃과의 중점 경계를 잘라 쓰고 원문 표본만 읽는다.
#[test]
fn partial_region_preserves_original_edges_indices_and_peak()
{
    let u = [0., 2., 3., 7., 15.];
    let v = [-3., 1., 2.];
    let region = Region { u_start: 2, u_count: 2, v_start: 1, v_count: 1 };
    let image = read_region(&u, &v, region, |page|
    {
        assert_eq!(page["selection"]["roi"], json!({"u_start":2,"u_count":2,"v_start":1,"v_count":1}));
    }).unwrap();
    assert_eq!(image.region, region);
    assert_eq!(image.u, [3., 7.]);
    assert_eq!(image.v, [1.]);
    assert_eq!(image.u_edges, [2.5, 5., 11.]);
    assert_eq!(image.v_edges, [-1., 1.5]);
    assert_eq!(image.samples[0].complex, Some([8., 0.]));
    assert_eq!(image.peak, Some(Peak { index: 1, magnitude: 9. }));
    for path in ["/selection/roi/u_start", "/u_indices/0", "/v_indices/0", "/u_coordinates_mm/0", "/v_coordinates_mm/0"]
    {
        assert!(read_region(&u, &v, region, |page|
        {
            *page.pointer_mut(path).unwrap() = json!(0);
        }).is_err());
    }
}

/// @brief 한 행을 두 요청으로 나눠도 다음 행이 바로 이어지고 마지막 열이 누락되지 않는다.
#[test]
fn wide_region_keeps_row_order_across_horizontal_pages()
{
    let u: Vec<_> = (0..1027).map(f64::from).collect();
    let region = Region { u_start: 2, u_count: 1025, v_start: 1, v_count: 2 };
    let mut starts = Vec::new();
    let image = read_region(&u, &[0., 1., 2.], region, |page|
    {
        let roi = &page["selection"]["roi"];
        starts.push((roi["u_start"].as_u64().unwrap(), roi["v_start"].as_u64().unwrap()));
    }).unwrap();
    assert_eq!(starts, [(2, 1), (1026, 1), (2, 2), (1026, 2)]);
    assert_eq!(image.samples.len(), 2050);
    assert_eq!(image.samples[1024].complex, Some([2054., 0.]));
    assert_eq!(image.samples[1025].complex, Some([2057., 0.]));
    assert_eq!(image.peak, Some(Peak { index: 2049, magnitude: 3081. }));
}

/// @brief 빈 영역, 끝점 초과와 정수 넘침을 원문 조회 전에 모두 거절한다.
#[test]
fn invalid_region_never_fetches_a_page()
{
    let full = Region::full(2, 2);
    for region in [
        Region::full(0, 1), Region::full(1, 0), Region { u_start: 1, ..full }, Region { v_start: 1, ..full },
        Region { u_start: usize::MAX, ..full }, Region { v_start: usize::MAX, ..full },
    ]
    {
        assert!(read_region(&[0., 1.], &[0., 1.], region, |_| panic!("잘못된 범위 조회")).is_err());
    }
    assert!(!Region::full(usize::MAX, 2).fits(usize::MAX, 2));
}

/// @brief 64×64 격자의 마지막 점과 두 페이지의 경계도 원본 그대로 표시한다.
#[test]
fn full_plane_keeps_every_sample_and_the_last_peak()
{
    let axis: Vec<_> = (0..64).map(f64::from).collect();
    let mut starts = Vec::new();
    let image = read(&axis, &axis, |page|
    {
        let selection = &page["selection"];
        assert_eq!(selection["stride"], 1);
        assert_eq!(selection["plane"], json!({"normal_axis":"z","index":0}));
        assert_eq!(selection["monitor_id"], "probe_magnetic");
        assert_eq!(selection["component"], "z");
        assert_eq!(selection["roi"]["u_count"], 64);
        assert_eq!(selection["roi"]["v_count"], 16);
        starts.push(selection["roi"]["v_start"].as_u64().unwrap());
    }).unwrap();
    assert_eq!(starts, [0, 16, 32, 48]);
    assert_eq!(image.samples.len(), 4096);
    assert_eq!(image.samples[1023].complex, Some([1024., 0.]));
    assert_eq!(image.samples[1024].complex, Some([1025., 0.]));
    assert_eq!(image.samples[4095].complex, Some([4096., 0.]));
    assert_eq!(image.peak, Some(Peak { index: 4095, magnitude: 4096. }));
    assert_eq!(image.frequency_hz, 2.5e9);
    assert_eq!(image.position_mm, 1.5);
}

/// @brief 두 번째 페이지의 원본이나 좌표가 다르면 첫 페이지도 단면으로 채택하지 않는다.
#[test]
fn different_source_or_short_row_rejects_the_entire_plane()
{
    let axis: Vec<_> = (0..33).map(f64::from).collect();
    for path in ["/source_ref/sha256", "/v_coordinates_mm/0", "/values_ri/0", "/phase_deg/0", "/state/0"]
    {
        assert!(read(&axis, &axis, |page|
        {
            if page["selection"]["roi"]["v_start"] != 0
            {
                *page.pointer_mut(path).unwrap() = Value::Null;
            }
        }).is_err());
    }
}

/// @brief 유한하지 않은 표본과 실제 영점을 구분하고 없는 위상을 만들지 않는다.
#[test]
fn nonfinite_and_zero_have_different_magnitudes()
{
    let image = read(&[1., 2.], &[1.], |page|
    {
        page["state"] = json!([["nonfinite","zero_magnitude_phase_undefined"]]);
        page["magnitude"] = json!([[null,0.]]);
        page["values_ri"] = json!([[null,[0.,0.]]]);
        page["phase_deg"] = json!([[null,null]]);
    }).unwrap();
    assert_eq!(image.samples[0].complex, None);
    assert_eq!(image.samples[0].magnitude, None);
    assert_eq!(image.samples[1].complex, Some([0., 0.]));
    assert_eq!(image.peak, Some(Peak { index: 1, magnitude: 0. }));
    assert!(image.samples.iter().all(|sample| sample.phase.is_none()));
}

/// @brief 다른 페이지에 같은 최대 크기가 있어도 표시 번호가 가장 작은 표본으로 이동한다.
#[test]
fn equal_peaks_keep_the_first_visible_sample()
{
    let axis: Vec<_> = (0..64).map(f64::from).collect();
    let image = read(&axis, &axis, |page|
    {
        page["magnitude"][0][3] = json!(5000.);
        page["values_ri"][0][3] = json!([3000., 4000.]);
        page["phase_deg"][0][3] = json!(53.13010235415598);
    }).unwrap();
    assert_eq!(image.peak, Some(Peak { index: 3, magnitude: 5000. }));
    assert_eq!(image.samples[3].complex, Some([3000., 4000.]));
}

/// @brief 모든 표본이 미기록이면 색 눈금의 상한과 최대점 이동 대상을 만들지 않는다.
#[test]
fn missing_samples_have_no_maximum()
{
    let image = read(&[1.], &[1.], |page|
    {
        page["state"] = json!([["nonfinite"]]);
        for key in ["magnitude", "values_ri", "phase_deg"]
        {
            page[key] = json!([[null]]);
        }
    }).unwrap();
    assert_eq!(image.peak, None);
}

/// @brief 실제 Hz 단면의 오른쪽 위에서 아래로 한 번 이동하면 끝에서 두 번째 행의 끝점이다.
#[test]
fn keyboard_follows_physical_axes_without_row_wrap()
{
    let next = |current, key| marker_index(current, 4, 6, key);
    assert_eq!(next(0, "end"), Some(23));
    assert_eq!(next(23, "down"), Some(19));
    assert_eq!(next(19, "up"), Some(23));
    assert_eq!(next(19, "right"), Some(19));
    assert_eq!(next(19, "left"), Some(18));
    assert_eq!(next(16, "left"), Some(16));
    assert_eq!(next(23, "up"), Some(23));
    assert_eq!(next(0, "down"), Some(0));
    assert_eq!(next(23, "home"), Some(0));
    assert_eq!(next(0, "tab"), None);
    assert_eq!(marker_index(0, 0, 1, "left"), None);
    assert_eq!(marker_index(0, 1, 1, "up"), Some(0));
}

/// @brief 비균일 축에서 중점 경계와 세로 방향을 사용하며 바깥 여백은 선택하지 않는다.
#[test]
fn picking_uses_cell_edges_and_positive_vertical_axis()
{
    assert!(edges(&[]).is_none());
    assert!(edges(&[1., 1.]).is_none());
    assert!(edges(&[2., 1.]).is_none());
    assert!(edges(&[f64::NAN]).is_none());
    let image = read(&[0., 1., 4.], &[0., 2.], |_| {}).unwrap();
    assert_eq!(image.u_edges, [-0.5, 0.5, 2.5, 5.5]);
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(620.), px(420.)));
    let pick = |x, y| image.pick(bounds, point(px(x), px(y)));
    assert_eq!(pick(109., 110.), Some(3));
    assert_eq!(pick(111., 110.), Some(4));
    assert_eq!(pick(309., 310.), Some(1));
    assert_eq!(pick(311., 310.), Some(2));
    assert_eq!(pick(4., 110.), None);
    let line = read(&[2.], &[5.], |_| {}).unwrap();
    assert_eq!(line.pick(bounds, bounds.center()), Some(0));
    assert_eq!(line.pick(bounds, bounds.center() + point(px(9.), px(0.))), None);
}

/// @brief 요청 영역의 평면 위치와 체적 범위를 성분별 Yee 좌표와 구분한다.
#[test]
fn requested_region_keeps_a_scalar_normal_or_an_interval()
{
    let mut request = json!({"x":[21.,25.],"y":[4.,7.],"z":2.});
    assert_eq!(region(&request), "요청 영역 (mm) · X 21…25 · Y 4…7 · Z 2");
    request["z"] = json!([2.5,3.]);
    assert!(region(&request).ends_with("Z 2.5…3"));
}

/// @brief 단위를 변환한 좌표에서 끝자리만 정돈하고 실제로 다른 인접 표본과 작은 값은 구분한다.
#[test]
fn coordinate_label_preserves_close_samples()
{
    use super::layout::millimeters;

    let axis = [1e-15, 4.500000000000001, 6.500000000000001];
    assert_eq!(millimeters(&axis, 0), axis[0].to_string());
    assert_eq!(millimeters(&axis, 1), "4.5");
    assert_eq!(millimeters(&axis, 2), "6.5");
    let close = [4.5, 4.500000000000001];
    assert_ne!(millimeters(&close, 0), millimeters(&close, 1));
}

/// @brief 좁은 창에서 축과 전체 번호의 높이를 남기되 큰 창의 기존 열지도는 유지한다.
#[test]
fn heatmap_follows_the_unobstructed_viewport()
{
    use super::layout::heatmap_height;
    use gpui::px;
    assert_eq!(heatmap_height(px(720.)), px(266.));
    assert_eq!(heatmap_height(px(244.)), px(168.));
    assert_eq!(heatmap_height(px(116.)), px(86.));
}

/// @brief 144 DPI에서 오류가 30픽셀을 차지한 직후와 경고가 해제된 직후에만 높이를 다시 맞춘다.
#[test]
fn field_warning_updates_the_rendered_height_without_a_focus_change()
{
    use super::layout::{heatmap_height, layout_changed};
    use gpui::{px, size};
    let pane = |height| size(px(692.), px(height));
    let normal = pane(299. / 1.5);
    let warning = pane(269. / 1.5);
    assert!(layout_changed(normal, warning));
    assert!(layout_changed(warning, normal));
    assert_eq!((heatmap_height(normal.height) - heatmap_height(warning.height)) * 1.5, px(30.));
    assert!(!layout_changed(warning, warning));
    assert!(!layout_changed(pane(760.), pane(740.)));
    assert!(layout_changed(warning, size(px(659.), warning.height)));
}

/// @brief 작은 창에서 도크와 범위 도구를 뺀 영역에만 두 열 배치를 적용한다.
#[test]
fn short_field_viewport_requires_room_for_both_columns()
{
    use super::layout::compact_columns;
    use gpui::{px, size};
    assert!(compact_columns(size(px(692.), px(148.))));
    assert!(compact_columns(size(px(692.), px(110.))));
    assert!(!compact_columns(size(px(580.), px(148.))));
    assert!(!compact_columns(size(px(1132.), px(690.))));
}
