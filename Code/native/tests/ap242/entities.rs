//! @brief 검증 기록 439의 해시 고정 사본에서 사용하는 Part 21 표현만 읽는다.
//! @details 제품의 임의 STEP 입력에는 OCCT 작업자를 사용한다. 이 리더는 시험 전용이다.

use std::collections::BTreeMap;

pub(super) type Data = BTreeMap<usize, String>;

/// @brief 고정 자료의 줄바꿈을 합치고 중복 엔티티 번호를 거절한다.
pub(super) fn parse(text: &str) -> Data
{
    assert!(text.contains("AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF"));
    let body = text.split_once("DATA;").unwrap().1.split_once("ENDSEC;").unwrap().0;
    let mut data = Data::new();
    for statement in body.split(';').map(str::trim).filter(|line| !line.is_empty())
    {
        let (key, value) = statement.strip_prefix('#').unwrap().split_once('=').unwrap();
        let id = key.trim().parse().unwrap();
        let value = value.split_ascii_whitespace().collect();
        assert!(data.insert(id, value).is_none(), "중복 엔티티 #{id}");
    }
    data
}

/// @brief 형식이 다른 참조를 묵인하지 않는다.
pub(super) fn read<'a>(data: &'a Data, id: usize, kind: &str) -> &'a str
{
    let value = &data[&id];
    assert_eq!(value.split_once('(').unwrap().0, kind, "엔티티 #{id}");
    value
}

/// @brief 참조 번호를 정의 순서대로 보존한다.
pub(super) fn refs(value: &str) -> Vec<usize>
{
    value.split('#').skip(1).map(|tail|
    {
        let end = tail.find(|c: char| !c.is_ascii_digit()).unwrap_or(tail.len());
        tail[..end].parse().unwrap()
    }).collect()
}

/// @brief 마지막 인수로 표시한 방향을 읽는다.
pub(super) fn forward(value: &str) -> bool
{
    match value.rsplit_once(',').unwrap().1
    {
        ".T.)" => true,
        ".F.)" => false,
        _ => panic!("방향 누락 {value}"),
    }
}

/// @brief 공간 점이나 방향의 세 성분만 허용한다.
pub(super) fn xyz(data: &Data, id: usize) -> [f64; 3]
{
    let value = &data[&id];
    assert!(value.starts_with("CARTESIAN_POINT(") || value.starts_with("DIRECTION("));
    let values = value.rsplit_once('(').unwrap().1.strip_suffix("))").unwrap();
    let coordinates: Vec<f64> = values.split(',').map(|number| number.parse().unwrap()).collect();
    assert!(coordinates.iter().all(|n| n.is_finite()));
    coordinates.try_into().unwrap()
}

/// @brief 위상 꼭짓점과 연결된 기하 점을 읽는다.
pub(super) fn vertex(data: &Data, id: usize) -> [f64; 3]
{
    let point = refs(read(data, id, "VERTEX_POINT"))[0];
    read(data, point, "CARTESIAN_POINT");
    xyz(data, point)
}
