//! @brief Gerber의 파일 단위 역할·극성과 객체마다 바뀔 수 있는 노광 상태를 구분한다.

mod recorded;
mod replay;

use super::{read_gerber_package, read_job_package, read_xnc_package};
use crate::Error;
use serde_json::json;

const LIMIT: usize = 768 * 1024;

/// @brief 같은 마스크 파일에서 두 노광 상태와 서로 다른 객체 이름을 기록한다.
fn mask(extra: &str) -> String
{
    format!("%FSLAX66Y66*%%MOMM*%{extra}%TF.FileFunction,Soldermask,Top*%%TF.FilePolarity,Negative*%
        %ADD10C,0.5*%D10*%LPD*%%TOTraceWaveId,first*%X1000000Y2000000D03*
        %TD*%%LPC*%%TOTraceWaveId,second*%X3000000Y4000000D03*M02*")
}

/// @brief 마지막 선언만 Job에 맞춘 파일은 단독 조회와 묶음 수신에서 모두 거절한다.
#[test]
fn contradictory_file_declarations_cannot_be_hidden_by_the_last_tag()
{
    let index = json!({"FilesAttributes":[
        {"Path":"mask.gbr","FileFunction":"Soldermask,Top","FilePolarity":"Negative"}
    ]}).to_string();
    for first in ["%TF.FileFunction,Soldermask,Bot*%", "%TF.FileFunction,Copper,L1,Top*%", "%TF.FilePolarity,Positive*%"]
    {
        let raw = mask(first);
        let files = [("board.gbrjob", index.as_bytes()), ("mask.gbr", raw.as_bytes())];
        assert!(matches!(read_gerber_package("mask.gbr", raw.as_bytes(), LIMIT), Err(Error::Conflict(_))));
        assert!(matches!(read_job_package(&files, LIMIT), Err(Error::Conflict(_))));
    }
}

/// @brief 같은 값의 재선언은 허용하고 개별 객체의 dark·clear와 속성의 교체를 보존한다.
#[test]
fn repeated_equivalent_headers_keep_both_object_polarities()
{
    let raw = mask(r"%TF.FileFunction,Soldermask, Top*%%TF.FilePolarity,\u004Eegative*%");
    let received = read_gerber_package("mask.gbr", raw.as_bytes(), LIMIT).unwrap();
    let plain = read_gerber_package("mask.gbr", mask("").as_bytes(), LIMIT).unwrap();
    assert_eq!(received, plain);
    let image = &received["records"][0]["data"];
    assert_eq!(image["file_attributes"][".FilePolarity"], json!(["Negative"]));
    assert_eq!(image["objects"][0]["polarity"], "dark");
    assert_eq!(image["objects"][1]["polarity"], "clear");
    assert_eq!(image["objects"][0]["attributes"]["TraceWaveId"], json!(["first"]));
    assert_eq!(image["objects"][1]["attributes"]["TraceWaveId"], json!(["second"]));
}

/// @brief 도금·비도금이 함께 적힌 XNC는 거부하되 같은 역할의 반복과 도구 설명 교체는 허용한다.
#[test]
fn xnc_rejects_conflicting_roles_without_freezing_other_attributes()
{
    let source = "M48\n; #@! TF.FileFunction,Plated,1,2,PTH\n; #@! TF.GenerationSoftware,first\n\
        ; #@! TF.FileFunction, Plated ,1,2,PTH\n; #@! TF.GenerationSoftware,second\n\
        METRIC\nT01C0.35\n%\nT01\nG05\nX1.0Y2.0\nM30\n";
    let received = read_xnc_package("via.xnc", source.as_bytes(), LIMIT).unwrap();
    let data = &received["records"][0]["data"];
    assert_eq!(data["plating"], "plated");
    assert_eq!(data["file_attributes"][".GenerationSoftware"], json!(["second"]));
    let conflict = source.replacen("Plated,1,2,PTH", "NonPlated,1,2,NPTH", 1);
    assert!(matches!(read_xnc_package("via.xnc", conflict.as_bytes(), LIMIT), Err(Error::Conflict(_))));
}
