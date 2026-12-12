//! @brief 실제 NF2FF의 선택 표본과 전체 방위각 CSV 및 조건 파일을 승인 사본과 대조한다.

use crate::Error;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const ENVIRONMENT: &str = "TRACEWAVE_S30_POLARIZATION";
const CSV: &str = "편파-3.4GHz-30도.csv";

/// @brief 독립 사본에서 실행마다 달라지는 쓰기 잠금을 제외한 모든 파일의 해시를 읽는다.
fn files(directory: &Path) -> BTreeMap<PathBuf, String>
{
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap()
    {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir()
        {
            result.extend(files(&path));
        }
        else if entry.file_name() != ".write.lock"
        {
            result.insert(path.clone(), sha256(&fs::read(path).unwrap()));
        }
    }
    result
}

/// @brief 모든 방위각의 15개 열을 화면 표시 반올림 전 수치와 상태에 각각 대조한다.
fn verify_csv(bytes: &[u8], page: &Value)
{
    let lines = std::str::from_utf8(bytes).unwrap().lines().skip(1).collect::<Vec<_>>();
    assert_eq!(lines.len(), 12);
    assert_eq!(page["phi_deg"].as_array().unwrap().len(), lines.len());
    for (index, line) in lines.iter().enumerate()
    {
        let cells = line.split(',').collect::<Vec<_>>();
        assert_eq!(cells.len(), 15);
        let theta = &page["e_theta"][0][index];
        let phi = &page["e_phi"][0][index];
        let polar = &page["polarization"][0][index];
        let right = &polar["rhcp_ri"];
        let left = &polar["lhcp_ri"];
        let values = [
            &page["frequency_hz"][1], &page["theta_deg"][0], &page["phi_deg"][index],
            &theta[0], &theta[1], &phi[0], &phi[1], &right[0], &right[1], &left[0], &left[1],
            &polar["axial_ratio_db"], &polar["axial_ratio_state"], &polar["relative_phase_deg"],
            &polar["relative_phase_state"],
        ];
        for (cell, value) in cells.into_iter().zip(values)
        {
            if let Some(state) = value.as_str()
            {
                assert_eq!(cell, state);
            }
            else
            {
                assert_eq!(cell.parse::<f64>().unwrap(), value.as_f64().unwrap());
            }
        }
    }
}

/// @brief 3.4 GHz와 θ 30도에서의 직접 표본, 내보내기 및 같은 경로 재시도 후 원본을 확인한다.
#[test]
#[ignore = "436 편파 수치 승인 프로젝트와 CSV 및 조건 파일이 필요합니다."]
fn recorded_s30_polarization_keeps_the_approved_export_and_source()
{
    let base = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(ENVIRONMENT, root.path(), "Rust",
        "c54a06dba80682729c3de3421a9cf5d49bcd1f07a95f05061a92fd151c858713");
    let before = files(&project.root);
    assert_eq!(before.len(), 63);
    let source = json!({"kind":"solver", "artifact_id":"b6e59e39-030f-4eaa-981e-697346ca73a7"});
    let detail = project.describe_result(&source).unwrap();
    let pin = &detail["pin"];
    let request = json!({"frequency_index":1, "theta_offset":1, "theta_limit":1});
    let page = project.read_pinned_radiation(&source, pin, &request).unwrap();
    assert_eq!(page["snapshot"]["revision_id"], "3fd6a8f3-28a7-43f3-b883-f36a3da961b8");
    assert_eq!(page["snapshot"]["snapshot_id"], "83a925b7-caad-49ab-af75-cf5afbe1d31a");
    assert_eq!(page["source_refs"][0]["sha256"], "a6f3b7fc4f5cfd47fe71c8c61606c01e2e65bb4c36cb1225517ec3692d209136");
    assert_eq!(page["frequency_hz"][1].as_f64(), Some(3.4e9));
    assert_eq!(page["theta_deg"][0].as_f64(), Some(30.0));
    assert_eq!(page["phi_deg"][1].as_f64(), Some(30.0));
    let polar = &page["polarization"][0][1];
    assert_eq!(polar["axial_ratio_state"], "elliptical");
    assert!((polar["axial_ratio_db"].as_f64().unwrap() - 26.64762708).abs() < 5e-9);
    assert!((polar["relative_phase_deg"].as_f64().unwrap() + 173.98344798).abs() < 5e-9);

    let output = tempfile::tempdir().unwrap();
    let path = output.path().join(CSV);
    let export = project.prepare_radiation_export(&source, pin, 1, 1).unwrap();
    let conditions = export.save_to(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    let metadata = fs::read(&conditions).unwrap();
    assert_eq!(sha256(&bytes), "179aa0286fe7b8ef84226bc853fb56f9c1f4b6594441230821994e452897dac2");
    let approved = fs::read(base.join(format!("{CSV}.conditions.json"))).unwrap();
    assert_eq!(sha256(&approved), "82ec4d23af238ea127e80f6fdb44fa85bfd77ad57e90b9f6909a9a2380944c43");
    assert_eq!(bytes, fs::read(base.join(CSV)).unwrap());
    verify_csv(&bytes, &page);
    let saved: Value = serde_json::from_slice(&metadata).unwrap();
    let original: Value = serde_json::from_slice(&approved).unwrap();
    assert_eq!(saved, original);
    let mut expected = serde_json::to_vec_pretty(&original).unwrap();
    expected.push(b'\n');
    assert_eq!(metadata, expected);
    assert_eq!(saved["pin"], *pin);
    assert_eq!(saved["data_sha256"], sha256(&bytes));
    assert_eq!(saved["polarization_convention"], page["polarization_convention"]);
    assert_eq!(saved["interpolation"], "none");
    assert_eq!(saved["physics_validated"], false);

    let repeated = project.prepare_radiation_export(&source, pin, 1, 1).unwrap();
    assert!(matches!(repeated.save_to(&path), Err(Error::Conflict(_))));
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read(conditions).unwrap(), metadata);
    let mut wrong = pin.clone();
    wrong["identity_hash"] = json!("0".repeat(64));
    assert!(matches!(project.prepare_radiation_export(&source, &wrong, 1, 1), Err(Error::Integrity(_))));
    assert!(matches!(project.prepare_radiation_export(&source, pin, 2, 1), Err(Error::Resource(_))));
    assert!(matches!(project.prepare_radiation_export(&source, pin, 1, 7), Err(Error::Resource(_))));
    assert_eq!(files(&project.root), before);
}
