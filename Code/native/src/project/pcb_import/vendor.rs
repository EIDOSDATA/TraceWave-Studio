//! @brief 공개 제조사 카드의 정확한 ZIP 또는 개별 원문을 검증하고 동박 출처를 남긴다.

use super::*;
use std::io::{Cursor,Read};
use zip::ZipArchive;

mod geometry;
mod gerber;
mod qorvo;
mod renesas;
mod ti;

const MAX_VENDOR_MEMBER: u64 = 1024*1024;
const RENESAS_ARCHIVE: &str = "65efabf76029e597ed93f478bb11051c3bd575babfd5820789646b2b0b1c6cc2";
const ORIGIN_ERROR: Error = Error::Integrity("선택한 제조사 예제와 원문이 다릅니다. 해당 멤버 또는 공식 ZIP을 선택하십시오.");

struct Card
{
    format: &'static str,
    member: &'static str,
    sha256: &'static str,
    archive_sha256: &'static str,
    revision: &'static str,
    family: Family,
}

#[derive(Clone,Copy)]
enum Family
{
    Renesas,
    Ti,
    Qorvo,
}

const CARDS: &[Card] = &[
    renesas_card("vendor_renesas_ifa","ant_ifa.dxf","3977b8e4f5f01431753b4ad8c1ae6a8fa93ab7416957f755e6df61041b41e2e8"),
    renesas_card("vendor_renesas_ifa_v1","ant_ifa-v1.dxf","bc6c31448a88ea977e9501012a3be7e9d4dd0e1e059563854c9675857806369b"),
    renesas_card("vendor_renesas_ifa_v2","ant_ifa-v2.dxf","feb6161dda5a9f543f361dac6be983317dbab622bad8045ff905020b7c3a2d2f"),
    renesas_card("vendor_renesas_ifa_ss","ant_ifa_ss.dxf","868d50e3f5c5d3ee1960d3536661b709ec5ea0cccbca742e7f71bdf5c83830f6"),
    renesas_card("vendor_renesas_zor","ant_zor.dxf","ff4c311ad226c4c38d72a1266355f51208e88e5aba4149378bbb4dfd130bc617"),
    Card {format:"vendor_ti_cc2511",member:"IFA_USB.spl",revision:"CC2511 USB Dongle 1.3 / AN043",
        archive_sha256:"554fc9527ba4ad0b35172b1771f4ba9f188725a3e7618560daa51b2f746c2689",
        sha256:"a3828d60e68a181ae70f20c8b4c442e3280e2da64a94113e227e9d4d35bc04a1",family:Family::Ti},
    Card {format:"vendor_ti_cc25xx_dipole",member:"CC25xx_Folded_Dipole.spl",revision:"CC2500EM FD 1.1 / DN004",
        archive_sha256:"6f96cc25788f2f079e80fb9847c51234c8597367f36acee21f09dad0aec5cf04",
        sha256:"1736564ac3d74726cf3c86f2abb11161d3ae56a1bf82de8d91c22a6d2d7ef424",family:Family::Ti},
    Card {format:"vendor_qorvo_wb003",member:"WB003/Gerber_Files/Mini-Hoe_Antenna_Gerbers.zip",
        revision:"WB003 Mini-Hoe / Gerber 2017-08-28 / DW1000 채널 5",
        archive_sha256:"2b31dfc905f148d4fbee25625f11de24f1d613020fbba40ecd85fc478f82973d",
        sha256:"7fb9bb0efb678225639692f257421e6c42eaa444e8888a27b90a4ced826214d9",family:Family::Qorvo},
];

const fn renesas_card(format: &'static str, member: &'static str, sha256: &'static str) -> Card
{
    Card {format,member,sha256,archive_sha256:RENESAS_ARCHIVE,revision:"AN-B-027 Rev. 2.5",family:Family::Renesas}
}

pub(super) fn formats() -> impl Iterator<Item=&'static str>
{
    CARDS.iter().map(|card| card.format)
}

fn card(format: &str) -> Result<&'static Card>
{
    CARDS.iter().find(|card| card.format == format).ok_or(Error::Unsupported("이 제조사 원문의 네이티브 읽기가 준비되지 않았습니다."))
}

fn public_card(card: &Card) -> Result<Value>
{
    let &(_,label,description,source_url) = VENDORS.iter().find(|row| row.0 == card.format)
        .ok_or(Error::Integrity("제조사 원문에 공개 설명이 필요합니다."))?;
    Ok(json!({"format":card.format,"label":label,"description":description,"source_url":source_url,
        "member":card.member,"sha256":card.sha256,"archive_sha256":card.archive_sha256,"revision":card.revision}))
}

pub(super) fn expected_card(format: &str) -> Result<Value>
{
    public_card(card(format)?)
}

/// @brief 제조사 카드와 해석한 기하 경계의 실제 소스 출처를 고정한다.
pub(super) fn identity(format: &str) -> Result<Value>
{
    let card = card(format)?;
    let reader = match card.family
    {
        Family::Renesas => json!({"dxf":sha256(include_bytes!("vendor/renesas.rs"))}),
        Family::Ti => json!({"spl":sha256(include_bytes!("vendor/ti.rs")),"composition":sha256(include_bytes!("vendor/gerber.rs")),
            "gerber":crate::project::drawing::pcb_board::cam::input::gerber_identity()?["source_sha256"]}),
        Family::Qorvo => json!({"wb003":sha256(include_bytes!("vendor/qorvo.rs")),"composition":sha256(include_bytes!("vendor/gerber.rs")),
            "gerber":crate::project::drawing::pcb_board::cam::input::gerber_identity()?["source_sha256"]}),
    };
    let source = json!({"entry":sha256(include_bytes!("vendor.rs")),"reader":reader,
        "geometry":sha256(include_bytes!("vendor/geometry.rs")),"rings":sha256(include_bytes!("manufacturing/regions.rs")),
        "card":public_card(card)?,
        "archive_reader":"zip-4.6.1","polygon_validation":"geo-0.34.0","polygon_overlay":"i_overlay-9.2.1-i64"});
    Ok(json!({"profile_id":"rfad.native-vendor-pattern-parser/0.1","engine":"rust","entry_sha256":source["entry"],
        "source_sha256":canonical_hash(&source)?}))
}

/// @brief 단일 원문을 봉인하고 검토한 제조사 경계와 그 적용 범위를 공개 보고서로 제공한다.
pub(super) fn package(format: &str, name: &str, raw: &[u8]) -> Result<Value>
{
    let card = card(format)?;
    let digest = sha256(raw);
    let member = if digest == card.archive_sha256
    {
        Some(read_member(raw,card.member,card.sha256)?)
    }
    else if digest == card.sha256
    {
        None
    }
    else
    {
        return Err(ORIGIN_ERROR);
    };
    let member = member.as_deref().unwrap_or(raw);
    let mut losses = vec![loss("vendor_scope","동박만 가져옵니다. 보드, 급전, 포트, 물성은 기존 값이 유지되며 새 도체의 해석 포함은 꺼져 있습니다.")];
    let (input,anchor,members) = match card.family
    {
        Family::Renesas => (renesas::read(member,card.member,&mut losses)?,[0.0,0.0],Vec::new()),
        Family::Ti =>
        {
            let (copper,anchor) = ti::read(member,card.member,&mut losses)?;
            (copper,anchor,Vec::new())
        }
        Family::Qorvo =>
        {
            let (copper,members) = qorvo::read(member,&mut losses)?;
            (copper,[0.0,0.0],members)
        }
    };
    let regions = geometry::regions(input,&mut losses)?;
    let data = json!({"schema":"rfad.vendor-pattern-read/0.1","version":card.revision,"card":public_card(card)?,
        "regions":regions,"placement_anchor_mm":anchor,"members":members,"losses":losses});
    let losses: Vec<_> = losses.into_iter().map(|mut row| {
        row["path"] = json!(name);
        row
    }).collect();
    Ok(json!({"schema":"rfad.pcb-parse/0.1","format":format,"records":[{"path":name,"data":data}],
        "mapping":[],"losses":losses,"raw_preservation_required":true,"manufacturing_verified":false,"physics_verified":false}))
}

fn read_member(raw: &[u8], name: &str, digest: &str) -> Result<Vec<u8>>
{
    let mut zip = ZipArchive::new(Cursor::new(raw)).map_err(|_| Error::Schema("공급사 ZIP을 읽을 수 없습니다."))?;
    let mut entry = zip.by_name(name).map_err(|_| Error::Integrity("공급사 ZIP에서 검토한 원문을 찾지 못했습니다."))?;
    let size = entry.size();
    if size > MAX_VENDOR_MEMBER
    {
        return Err(Error::Resource("공급사 ZIP 멤버가 읽기 상한을 초과했습니다."));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    entry.by_ref().take(size+1).read_to_end(&mut bytes).map_err(|_| Error::Schema("공급사 ZIP 원문을 읽을 수 없습니다."))?;
    if bytes.len() as u64 != size || sha256(&bytes) != digest
    {
        return Err(Error::Integrity("공급사 ZIP 멤버가 검토한 원문 해시와 다릅니다."));
    }
    Ok(bytes)
}

fn loss(code: &str, message: &str) -> Value
{
    json!({"code":code,"message":message,"raw_preserved":true})
}
