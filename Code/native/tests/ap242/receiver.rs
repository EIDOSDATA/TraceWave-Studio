//! @brief 과거 AP242 수신 기록을 원본과 대조한다. 독립 수신기를 새로 실행하는 시험은 별도다.

mod checks;
mod logs;
mod tests;

use super::{ORIGINALS, entities};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// @brief 고체 ID는 파일 내부에서만 유효하며, 판본 재시도 횟수로 고체 수를 늘리지 않는다.
struct Source
{
    instances: usize,
    solids: BTreeSet<usize>,
    bounds: usize,
    cylinders: BTreeSet<usize>,
}

impl Source
{
    /// @brief 공통 Part 21 파서에서 원본의 고체와 원통면의 실제 경계 루프를 추출한다.
    fn parse(data: &entities::Data) -> Self
    {
        let mut solids = BTreeSet::new();
        let mut cylinders = BTreeSet::new();
        let mut bounds = 0;
        for (&id, value) in data
        {
            if value.starts_with("MANIFOLD_SOLID_BREP(")
            {
                solids.insert(id);
            }
            if value.starts_with("ADVANCED_FACE(")
            {
                let links = entities::refs(value);
                let bound = entities::read(data, links[0], "FACE_BOUND");
                bounds += 1;
                if data[&links[1]].starts_with("CYLINDRICAL_SURFACE(")
                {
                    let ring = entities::refs(bound)[0];
                    entities::read(data, ring, "EDGE_LOOP");
                    assert!(cylinders.insert(ring));
                }
            }
        }
        Self {instances:data.len(), solids, bounds, cylinders}
    }
}

/// @brief 5개 STEP, 20개 실행 기록과 원본별 건너뛴 고체를 비교하고 보정 경고를 별도로 센다.
#[test]
#[ignore = "TRACEWAVE_AP242_ORIGINALS에 검증 기록 439의 STEP 및 strict·safe 로그가 필요합니다."]
fn recorded_imports_distinguish_skipped_solids_from_repaired_geometry()
{
    let folder = PathBuf::from(std::env::var_os("TRACEWAVE_AP242_ORIGINALS").unwrap());
    let mut totals = (0, 0, 0);
    for (name, digest, shells, cylinders) in ORIGINALS
    {
        let path = folder.join(format!("{name}.step"));
        let raw = logs::checked(&path, digest).unwrap();
        let source = Source::parse(&entities::parse(&raw));
        assert_eq!(source.solids.len(), shells);
        assert_eq!(source.cylinders.len(), cylinders);
        let strict = logs::read(&folder, name, "strict.stdout");
        let failure = logs::read(&folder, name, "strict.stderr");
        let safe = logs::read(&folder, name, "safe.stdout");
        let repair = logs::read(&folder, name, "safe.stderr");
        assert!(checks::loaded(&strict, name, &source, 4), "{name} 무보정 입력");
        assert!(checks::strict(&failure, name, &source), "{name} 무보정 진단");
        assert!(checks::loaded(&safe, name, &source, 1), "{name} 보정 입력");
        let warnings = checks::safe(&repair, name, &source)
            .unwrap_or_else(|| panic!("{name} 보정 기록과 원본이 다릅니다."));
        println!("{name} 무보정 네 시도마다 누락한 고체 {:?}, 원통면 루프 {:?}, 보정 시 공차 경고 {warnings}건",
            source.solids, source.cylinders);
        totals.0 += source.solids.len();
        totals.1 += source.bounds;
        totals.2 += warnings;
        assert_eq!(std::fs::read(path).unwrap(), raw.as_bytes());
    }
    assert_eq!(totals, (14, 84, 8));
}
