//! @brief 보정을 거쳐 얻은 기존 BRL-CAD 광선 30개의 교점을 원문에서 구한 상자와 비교한다.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;

type Point = [f64; 3];

#[derive(Deserialize)]
pub(super) struct Sample
{
    pub case: String,
    rays: [String; 3],
    box_volume_mm3: f64,
}

/// @brief 검증 기록 439와 일치하는 NIRT 관측만 허용한다.
pub(super) fn load(folder: &Path) -> Vec<Sample>
{
    let bytes = std::fs::read(folder.join("BRL-CAD orthogonal rays.json")).unwrap();
    let hash = format!("{:x}", Sha256::digest(&bytes));
    assert_eq!(hash, "c2575706fde622a9ddb2521dabad0e41ae157202050b5a628bde23b19b379772");
    let samples: Vec<Sample> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(samples.len(), 10);
    samples
}

/// @brief 고정 NIRT 기록의 입사점, 출사점과 통과 길이를 세 축에서 각각 대조한다.
pub(super) fn verify(sample: &Sample, low: Point, high: Point, volume: f64)
{
    let mut measured = 1.0;
    for (axis, ray) in sample.rays.iter().enumerate()
    {
        let fields: Vec<&str> = ray.split(',').collect();
        let number = |index: usize| fields[index].parse::<f64>().unwrap();
        let center: Point = std::array::from_fn(|i| (low[i] + high[i]) * 0.5);
        let mut start = center;
        let mut end = center;
        start[axis] = low[axis];
        end[axis] = high[axis];
        for i in 0..3
        {
            assert!((number(3 + i) - start[i]).abs() <= 1e-6, "입사점 불일치 {ray}");
            assert!((number(7 + i) - end[i]).abs() <= 1e-6, "출사점 불일치 {ray}");
        }
        assert!((number(11) - (high[axis] - low[axis])).abs() <= 1e-6);
        measured *= number(11);
    }
    assert!((volume - measured).abs() <= 1e-6);
    assert!((volume - sample.box_volume_mm3).abs() <= 1e-6);
}
