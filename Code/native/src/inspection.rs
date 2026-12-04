//! @brief 저장 개정의 2D 설계와 봉인된 S11 표본을 조회한다.

use crate::{Error, Project, Result};
use serde_json::Value;
use std::f64::consts::TAU;
use uuid::Uuid;

/// @brief 원본 식별자와 폭을 가진 선형 도체의 표시 좌표다.
#[derive(Debug)]
pub struct Conductor
{
    pub id: Uuid,
    pub name: String,
    pub start_mm: [f64; 2],
    pub end_mm: [f64; 2],
    pub width_mm: f64,
}

/// @brief 기판의 외곽선과 확인 가능한 도체를 mm로 표현한다.
#[derive(Debug)]
pub struct BoardDrawing
{
    pub outline_mm: Vec<[f64; 2]>,
    pub conductors: Vec<Conductor>,
    pub omitted: usize,
}

/// @brief 현재 개정에 등록한 데이터의 이름과 생성 개정이다.
#[derive(Debug)]
pub struct NetworkDataset
{
    pub id: Uuid,
    pub name: String,
    pub created_revision: Uuid,
}

/// @brief 차트 데이터에서 값을 다시 계산하지 않고 선택할 수 있는 원본 표본이다.
#[derive(Debug)]
pub struct ReflectionSample
{
    pub frequency_hz: f64,
    pub value: Option<[f64; 2]>,
    pub status: String,
}

impl ReflectionSample
{
    /// @brief 유효한 복소값의 크기를 dB로 계산하고 0과 미정값은 None으로 반환한다.
    pub fn magnitude_db(&self) -> Option<f64>
    {
        let [real, imaginary] = self.value?;
        let magnitude = real.hypot(imaginary);
        (magnitude > 0.0 && magnitude.is_finite()).then(|| 20.0 * magnitude.log10())
    }
}

/// @brief 실수 기준 저항과 동일 기준면의 복소 반사계수로 임피던스를 구한다.
pub(crate) fn reflection_impedance([real,imaginary]: [f64; 2], resistance: f64) -> [Option<f64>; 2]
{
    let magnitude = real.hypot(imaginary);
    let denominator = (1.0 - real).powi(2) + imaginary.powi(2);
    if denominator <= 0.0
    {
        return [None,None];
    }
    [resistance * (1.0 - magnitude.powi(2)) / denominator, resistance * 2.0 * imaginary / denominator]
        .map(|value| value.is_finite().then_some(value))
}

/// @brief 봉인된 복소 자료의 첫 포트와 S11 원본 표본이다.
#[derive(Debug)]
pub struct Reflection
{
    pub port_id: Uuid,
    pub reference_plane: Option<String>,
    pub samples: Vec<ReflectionSample>,
}

impl Reflection
{
    /// @brief 주파수 축에서 가장 가까운 원본 표본을 반환하고 동률이면 낮은 주파수를 고른다.
    pub fn sample_index(&self, frequency_hz: f64) -> Option<usize>
    {
        if !frequency_hz.is_finite() || self.samples.is_empty()
        {
            return None;
        }
        let upper = self.samples.partition_point(|sample| sample.frequency_hz < frequency_hz);
        if upper == 0 || upper == self.samples.len()
        {
            return Some(upper.min(self.samples.len() - 1));
        }
        let lower = upper - 1;
        if frequency_hz - self.samples[lower].frequency_hz
            <= self.samples[upper].frequency_hz - frequency_hz
        {
            Some(lower)
        }
        else
        {
            Some(upper)
        }
    }
}

impl Project
{
    /// @brief 지정한 개정에서 참조와 리터럴을 읽고 표현 가능한 외곽과 도체를 반환한다.
    pub fn board_drawing(&self, revision: Uuid) -> Result<BoardDrawing>
    {
        read_board(&self.read_revision(revision)?)
    }

    /// @brief 지정 개정의 복소 자료 등록 목록을 원본 순서 그대로 반환한다.
    pub fn network_datasets(&self, revision: Uuid) -> Result<Vec<NetworkDataset>>
    {
        let document = self.read_revision(revision)?;
        let library = &document["extensions"]["rfad.network-library"];
        if library.is_null()
        {
            return Ok(Vec::new());
        }
        array(&library["datasets"])?.iter().map(|record| {
            Ok(NetworkDataset {
                id: identity(&record["id"])?,
                name: string(&record["name"])?,
                created_revision: identity(&record["created_revision"])?,
            })
        }).collect()
    }

    /// @brief 저장소의 해시 검증을 통과한 정규 자료에서 채널 0,0을 읽는다.
    pub fn reflection(&self, revision: Uuid, dataset: Uuid) -> Result<Reflection>
    {
        let raw = self.read_network_artifact(revision, dataset, "dataset")?;
        decode_reflection(&serde_json::from_slice(&raw)?)
    }
}

fn read_board(document: &Value) -> Result<BoardDrawing>
{
    let mut drawing = BoardDrawing { outline_mm: Vec::new(), conductors: Vec::new(), omitted: 0 };
    let board = &document["board"];
    if !board.is_null()
    {
        let outline = &board["outline"];
        drawing.outline_mm = match outline["kind"].as_str()
        {
            Some("rectangle") =>
            {
                match (length_mm(document, &outline["width"])?, length_mm(document, &outline["height"])?)
                {
                    (Some(w), Some(h)) if w > 0.0 && h > 0.0 =>
                    {
                        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h], [0.0, 0.0]]
                    }
                    _ => Vec::new(),
                }
            }
            Some("circle") =>
            {
                match (position(document, &outline["center"])?, length_mm(document, &outline["radius"])?)
                {
                    (Some([x, y]), Some(radius)) if radius > 0.0 =>
                    {
                        (0..=96).map(|step| {
                            let angle = f64::from(step) / 96.0 * TAU;
                            [x + radius * angle.cos(), y + radius * angle.sin()]
                        }).collect()
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        if drawing.outline_mm.is_empty()
        {
            drawing.omitted += 1;
        }
        if let Some(cutouts) = board["cutouts"].as_array()
        {
            drawing.omitted += cutouts.len();
        }
    }
    for geometry in array(&document["geometry"])?
    {
        if let Some(conductor) = read_conductor(document, geometry)?
        {
            drawing.conductors.push(conductor);
        }
        else
        {
            drawing.omitted += 1;
        }
    }
    Ok(drawing)
}

fn read_conductor(document: &Value, geometry: &Value) -> Result<Option<Conductor>>
{
    if geometry["kind"] != "line_path" || geometry["role"] == "keepout"
        || geometry["frame_id"] != document["frames"]["board"]["id"]
    {
        return Ok(None);
    }
    let (Some(start_mm), Some(end_mm), Some(width_mm)) = (
        position(document, &geometry["start"])?,
        position(document, &geometry["end"])?,
        length_mm(document, &geometry["width"])?,
    ) else
    {
        return Ok(None);
    };
    if width_mm <= 0.0 || start_mm == end_mm
    {
        return Err(Error::Schema("도체 폭과 선분 길이는 양수여야 합니다."));
    }
    let id = identity(&geometry["id"])?;
    let name = geometry["name"].as_str().map(str::to_owned).unwrap_or_else(|| id.to_string());
    Ok(Some(Conductor { id, name, start_mm, end_mm, width_mm }))
}

fn position(document: &Value, value: &Value) -> Result<Option<[f64; 2]>>
{
    if array(value)?.len() != 2
    {
        return Err(Error::Schema("평면 좌표에는 X와 Y가 필요합니다."));
    }
    Ok(length_mm(document, &value[0])?
        .zip(length_mm(document, &value[1])?)
        .map(|(x, y)| [x, y]))
}

pub(crate) fn length_mm(document: &Value, value: &Value) -> Result<Option<f64>>
{
    let mut quantity = value;
    if let Some(parameter) = value["parameter_id"].as_str()
    {
        quantity = &document["parameters"][parameter]["quantity"];
    }
    if quantity["dimension"] != "length"
    {
        return Err(Error::Unit("기판 표시에는 길이 수량이 필요합니다."));
    }
    if quantity["value_si"].is_null()
    {
        return Ok(None);
    }
    let mm = numeric(&quantity["value_si"])? * 1000.0;
    if mm.abs() > 1e9
    {
        return Err(Error::Unit("기판 좌표가 표시 범위를 벗어났습니다."));
    }
    Ok(Some(mm))
}

pub(crate) fn decode_reflection(data: &Value) -> Result<Reflection>
{
    if data["schema"] != "rfad.network-data/0.1"
    {
        return Err(Error::Version("지원하지 않는 정규 복소 자료 형식입니다."));
    }
    if data["parameter_kind"] != "S" || data["unit"] != "1"
    {
        return Err(Error::Unsupported("S11을 읽으려면 S 파라미터 자료가 필요합니다."));
    }
    let port_id = identity(&data["port_ids"][0])?;
    let reference_plane = data["reference_planes"][0].as_str().map(str::to_owned);
    let frequency = array(&data["frequency_hz"])?;
    let values = array(&data["values_ri"])?;
    let valid = array(&data["valid_mask"])?;
    let statuses = array(&data["sample_status"])?;
    if frequency.is_empty() || frequency.len() != values.len() || frequency.len() != valid.len()
        || frequency.len() != statuses.len()
    {
        return Err(Error::Integrity("복소 자료의 주파수 축과 표본 수가 다릅니다."));
    }
    let mut samples = Vec::with_capacity(frequency.len());
    let mut previous = None;
    for (index, frequency_hz) in frequency.iter().enumerate()
    {
        let frequency_hz = numeric(frequency_hz)?;
        if frequency_hz < 0.0 || previous.is_some_and(|value| frequency_hz <= value)
        {
            return Err(Error::Integrity("주파수 축은 0 이상에서 엄격히 증가해야 합니다."));
        }
        previous = Some(frequency_hz);
        let status = string(&statuses[index][0][0])?;
        let valid = valid[index][0][0].as_bool()
            .ok_or(Error::Integrity("S11 표본에 유효 상태가 없습니다."))?;
        if valid != (status == "valid")
        {
            return Err(Error::Integrity("S11 표본 상태와 유효 표식이 다릅니다."));
        }
        let value = if valid
        {
            let complex = array(&values[index][0][0])?;
            if complex.len() != 2
            {
                return Err(Error::Integrity("S11 표본에는 실수부와 허수부가 필요합니다."));
            }
            Some([numeric(&complex[0])?, numeric(&complex[1])?])
        }
        else
        {
            None
        };
        samples.push(ReflectionSample { frequency_hz, value, status });
    }
    Ok(Reflection { port_id, reference_plane, samples })
}

fn array(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("자료 배열이 필요합니다."))
}

fn numeric(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite())
        .ok_or(Error::Unit("유한한 수량이 필요합니다."))
}

fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|id| id.parse().ok()).ok_or(Error::Schema("UUID가 필요합니다."))
}

fn string(value: &Value) -> Result<String>
{
    value.as_str().map(str::to_owned).ok_or(Error::Schema("문자열 값이 필요합니다."))
}
