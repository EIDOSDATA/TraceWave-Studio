//! @brief 공개 RC10의 발행 판과 적용 지역을 고정한 대역 초안을 제공한다.

use super::fields::{blank,quantity};
use crate::{Error,Result};
use serde_json::{Value,json};

struct Preset
{
    id: &'static str,
    name: &'static str,
    version: &'static str,
    scope: &'static str,
    url: &'static str,
    band: [f64;2],
    reference: Option<f64>,
    samples: Samples,
}

enum Samples
{
    Linear,
    Channels {start:u32,end:u32,step:usize},
    Listed(&'static [f64]),
}

const LTE: &str = "https://www.etsi.org/deliver/etsi_ts/136100_136199/136101/17.18.00_60/ts_136101v171800p.pdf";
const PRESETS: &[Preset] = &[
    Preset {id:"ble-centers/0.1",name:"Bluetooth LE 40채널 중심",version:"Bluetooth Core 7.0, LE RFPHY 2절",scope:"LE 공통 PHY",
        url:"https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core_v7.0/out/en/low-energy-controller/radiophysical-layer-rfphy--specification.html",
        band:[2402.0,2480.0],reference:None,samples:Samples::Channels {start:2402,end:2480,step:2}},
    Preset {id:"wifi-americas-centers/0.1",name:"Wi-Fi 2.4 GHz 채널 1~11 중심",version:"Cisco Aironet OL-4232-01, 표 2-1",scope:"미주 기기 예시 (-A)",
        url:"https://www.cisco.com/E-Learning/bulk/guest/celc/fwl/index/pedia/FWL_CommandReference.pdf",
        band:[2412.0,2462.0],reference:None,samples:Samples::Channels {start:2412,end:2462,step:5}},
    Preset {id:"lorawan-eu868/0.1",name:"LoRaWAN EU863-870",version:"LoRa Alliance RP002-1.0.3, 2.4.2절",scope:"EU863-870 채널 계획",
        url:"https://lora-alliance.org/wp-content/uploads/2021/05/RP002-1.0.3-FINAL-1.pdf",
        band:[863.0,870.0],reference:None,samples:Samples::Listed(&[868.1,868.3,868.5])},
    Preset {id:"uwb-ch5/0.1",name:"UWB 채널 5 공칭 폭",version:"Qorvo APR005 Rev. A, p.1",scope:"EU 실내 RTLS 자료의 채널 폭",
        url:"https://www.qorvo.com/-/media/files/qorvopublic/application-notes/apr005-v12report-on-updated-tx-power-requirements-for-indoor-uwb-rtls-applications-in-the-eu.pdf",
        band:[6240.0,6739.2],reference:Some(6489.6),samples:Samples::Linear},
    Preset {id:"gnss-gps-l1/0.1",name:"GNSS GPS III L1 공칭 대역",version:"IS-GPS-200N, 3.3.1.1절",scope:"GPS III 이후 L1 신호 조건",
        url:"https://www.navcen.uscg.gov/sites/default/files/pdf/gps/IS-GPS-200N.pdf",
        band:[1560.075,1590.765],reference:Some(1575.42),samples:Samples::Linear},
    Preset {id:"lte-b3-ul/0.1",name:"셀룰러 LTE B3 상향",version:"ETSI TS 136 101 V17.18.0, 표 5.5-1",scope:"E-UTRA Band 3 UE 송신",
        url:LTE,band:[1710.0,1785.0],reference:None,samples:Samples::Linear},
    Preset {id:"lte-b3-dl/0.1",name:"셀룰러 LTE B3 하향",version:"ETSI TS 136 101 V17.18.0, 표 5.5-1",scope:"E-UTRA Band 3 UE 수신",
        url:LTE,band:[1805.0,1880.0],reference:None,samples:Samples::Linear},
];

pub(super) fn choices() -> Vec<Value>
{
    PRESETS.iter().map(|row| json!({"id":row.id,"name":row.name,"version":row.version,"scope":row.scope})).collect()
}

/// @brief 원문이 제공한 주파수만 채우고 사용자가 정할 측정 조건은 미정으로 둔다.
pub(super) fn draft(id: &Value) -> Result<Value>
{
    let row = PRESETS.iter().find(|row| *id == row.id)
        .ok_or(Error::Unsupported("지원하는 대역 프리셋 판을 선택하십시오.").at_field("preset_id"))?;
    let refs = json!([row.id,row.version,row.scope,row.url]);
    let frequency = |value| quantity(Some(value*1e6),"frequency","MHz","source_default",&refs);
    let [start,end] = row.band;
    let mut target = blank();
    target["name"] = json!(row.name);
    target["band"]["start"] = frequency(start);
    target["band"]["end"] = frequency(end);
    if let Some(value) = row.reference
    {
        target["band"]["reference"] = frequency(value);
    }
    target["band"]["sampling"] = match row.samples
    {
        Samples::Linear => json!({"kind":"linear","count":3}),
        Samples::Channels {start,end,step} => json!({"kind":"explicit","frequencies":
            (start..=end).step_by(step).map(|value| frequency(f64::from(value))).collect::<Vec<_>>()}),
        Samples::Listed(values) => json!({"kind":"explicit","frequencies":values.iter().copied().map(frequency).collect::<Vec<_>>()}),
    };
    target["source_refs"] = refs;
    Ok(target)
}
