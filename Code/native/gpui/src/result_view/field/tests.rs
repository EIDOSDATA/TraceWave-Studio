//! @brief 실제 조회와 같은 행 분할, 비균일 좌표, 단면 끝점과 결측 표본을 검증한다.

use super::{PlaneImage, geometry::edges, navigation::marker_index, properties::region};
use gpui::{Bounds, point, px, size};
use serde_json::{Value, json};

/// @brief 고정한 모니터와 좌표로 실제 단면 판독 함수를 호출하고 개별 응답을 변형할 수 있게 한다.
fn read(u: &[f64], v: &[f64], mut change: impl FnMut(&mut Value)) -> Result<PlaneImage, String>
{
    let monitor = json!({"monitor_id":"probe_magnetic","unit":"A*s/m","frequency_hz":[2.5e9],
        "source_ref":{"uri":"excitation-1/pcb_probe_H.h5","sha256":"original"}});
    let component = json!({"component":"z","coordinates_mm":{"x":u,"y":v,"z":[1.5]}});
    PlaneImage::read(&monitor, &component, 2, 0, |selection|
    {
        let roi = &selection["roi"];
        let start = roi["v_start"].as_u64().unwrap() as usize;
        let rows = roi["v_count"].as_u64().unwrap() as usize;
        let magnitudes: Vec<Vec<_>> = (start..start + rows).map(|row|
        {
            (0..u.len()).map(|column| (1 + row * u.len() + column) as f64).collect()
        }).collect();
        let values: Vec<Vec<_>> = magnitudes.iter().map(|row|
        {
            row.iter().map(|value| [*value, 0.]).collect()
        }).collect();
        let mut page = json!({
            "selection":selection, "source_ref":monitor["source_ref"], "frequency_hz":2.5e9, "unit":"A*s/m",
            "u_axis":"x", "v_axis":"y", "normal_position_mm":1.5,
            "u_coordinates_mm":u, "v_coordinates_mm":&v[start..start + rows],
            "magnitude":magnitudes, "values_ri":values, "phase_deg":vec![vec![0.;u.len()];rows],
            "state":vec![vec!["valid";u.len()];rows],
        });
        change(&mut page);
        Ok(page)
    })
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
    assert_eq!(image.peak, Some(4096.));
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
    assert_eq!(image.peak, Some(0.));
    assert!(image.samples.iter().all(|sample| sample.phase.is_none()));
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
