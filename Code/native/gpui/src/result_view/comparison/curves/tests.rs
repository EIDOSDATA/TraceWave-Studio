//! @brief 곡선을 구분하는 원본과 표시 축, 숨김과 제거 후 번호를 대조한다.

use super::{Axis, Curve, Library, LIMIT, marker::Input};
use gpui::{Bounds, point, px, size};
use serde_json::{Value, json};

fn detail(id: usize) -> Value
{
    json!({"source":{"kind":"solver","artifact_id":id},"label":"같은 원본 이름",
        "pin":{"identity_hash":format!("id-{id}"),"dataset_sha256":"동일한 자료"},
        "descriptor":{"parameter_kind":"S","unit":"1"}})
}

fn curve(id: usize) -> Curve
{
    Curve
    {
        detail: detail(id),
        channel: [0, 0],
        axis: Axis::Scattering,
        marker: None,
        visible: true,
        points: vec![(1e9, Some(-10.)), (1.1e9, None)],
    }
}

/// @brief 숨김도 여덟 자리에 포함하고 비워진 번호만 재사용한다.
#[test]
fn hidden_rows_count_toward_limit_and_keep_their_identity()
{
    let mut library = Library::default();
    for index in 0..LIMIT
    {
        assert_eq!(library.available(&detail(index)).unwrap(), index);
        library.slots[index] = Some(curve(index));
    }
    library.slots[2].as_mut().unwrap().visible = false;
    assert_eq!(library.visible(), 7);
    assert!(library.available(&detail(2)).unwrap_err().contains("3번"));
    assert!(library.available(&detail(8)).unwrap_err().contains("8개"));
    library.remove(2);
    assert_eq!(library.selected, Some(3));
    assert_eq!(library.available(&detail(8)).unwrap(), 2);
    library.remove(7);
    assert_eq!(library.selected, Some(6));
    for index in 0..7
    {
        library.remove(index);
    }
    assert_eq!(library.selected, None);
}

/// @brief 동일한 색 번호의 선택은 그리기 순서만 바꾸며 다른 종류의 축과 결측 표본을 건드리지 않는다.
#[test]
fn selected_line_is_last_on_its_own_axis()
{
    let mut library = Library::default();
    for index in 0..4
    {
        library.slots[index] = Some(curve(index));
    }
    library.selected = Some(0);
    library.slots[1].as_mut().unwrap().axis = Axis::Impedance;
    library.slots[2].as_mut().unwrap().visible = false;
    let plotted = library.lines(Axis::Scattering);
    assert_eq!(plotted.iter().map(|line| line.number).collect::<Vec<_>>(), [4, 1]);
    assert_eq!(plotted[1].points[1], (1.1e9, None));
    assert_eq!(library.lines(Axis::Impedance)[0].number, 2);
    assert!(library.lines(Axis::Admittance).is_empty());
}

/// @brief S와 지멘스의 기호가 같아도 크기를 같은 축으로 읽지 않는다.
#[test]
fn kind_and_unit_must_both_match()
{
    for (kind, unit, expected) in [("S", "1", "dB"), ("Z", "ohm", "Ω"), ("Y", "S", "S")]
    {
        let value = json!({"descriptor":{"parameter_kind":kind, "unit":unit}});
        assert_eq!(Axis::read(&value).unwrap().labels(), (kind, expected));
    }
    assert!(Axis::read(&json!({"descriptor":{"parameter_kind":"S","unit":"S"}})).is_err());
}

/// @brief 축 전체에서 클릭한 실제 위치로 불균일한 원본을 찾고 결측과 범위 밖 클릭을 구별한다.
#[test]
fn pointer_uses_shared_extent_and_recorded_positions()
{
    let mut library = Library::default();
    let mut sample = curve(0);
    sample.points.push((1.9e9, Some(-3.)));
    library.slots[0] = Some(sample);
    let axis = Axis::Scattering;
    let bounds = Bounds::new(point(px(10.), px(10.)), size(px(100.), px(30.)));
    let pick = |x| Input::Point(bounds, [0., 2e9], point(px(x), px(20.)));
    assert!(library.mark(axis, 0, pick(9.)).is_none());
    assert_eq!(library.selected, None);
    library.mark(axis, 0, pick(60.)).unwrap();
    assert_eq!(library.readout(axis).unwrap().index, 0);
    library.mark(axis, 0, pick(85.)).unwrap();
    let middle = library.readout(axis).unwrap();
    assert_eq!(middle.index, 1);
    assert!(middle.label.contains("크기 미표시"));
    library.mark(axis, 0, pick(86.)).unwrap();
    assert_eq!(library.readout(axis).unwrap().index, 2);
}

/// @brief 화면 반올림이 같은 두 주파수도 원본이 다르면 대응시키지 않는다.
#[test]
fn peers_require_exact_frequency_visible_line_and_same_axis()
{
    let mut library = Library::default();
    let axis = Axis::Scattering;
    for index in 0..5
    {
        library.slots[index] = Some(curve(index));
    }
    library.slots[1].as_mut().unwrap().points[0].0 = 1e9_f64.next_up();
    library.slots[2].as_mut().unwrap().points[0].1 = None;
    library.slots[3].as_mut().unwrap().axis = Axis::Admittance;
    library.slots[4].as_mut().unwrap().visible = false;
    library.mark(axis, 0, Input::Key("home")).unwrap();
    let reading = library.readout(axis).unwrap();
    assert_eq!(reading.peers.len(), 2);
    assert!(reading.peers[0].1.contains("주파수 미기록"));
    assert!(reading.peers[1].1.contains("크기 미표시"));
    assert!(reading.caption().contains("원본 1000000000 Hz"));
    assert!(library.readout(Axis::Admittance).is_none());
}

/// @brief 숨긴 원본의 옛 명령과 재사용한 번호의 잔여 표본을 차단한다.
#[test]
fn marker_belongs_to_the_pinned_curve()
{
    let axis = Axis::Scattering;
    let mut library = Library::default();
    library.slots[0] = Some(curve(0));
    library.slots[1] = Some(curve(1));
    library.mark(axis, 0, Input::Key("end")).unwrap();
    library.slots[0].as_mut().unwrap().visible = false;
    assert!(library.readout(axis).is_none());
    assert!(library.mark(axis, 0, Input::Key("left")).is_none());
    assert!(library.mark(axis, 1, Input::Key("tab")).is_none());
    assert_eq!(library.selected, Some(0));
    library.slots[0].as_mut().unwrap().visible = true;
    assert_eq!(library.readout(axis).unwrap().index, 1);
    library.remove(0);
    library.slots[0] = Some(curve(2));
    library.selected = Some(0);
    assert!(library.readout(axis).is_none());
}
