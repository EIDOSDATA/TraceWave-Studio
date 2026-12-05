//! @brief PDF에 허용된 글꼴을 고정하고 실제 도면 문자열의 글리프와 원문을 연결한다.

use super::{rows, publication::FILE_LIMIT};
use crate::project::{read_limited, sha256};
use crate::{Error, Result};
use serde_json::{Value,json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use subsetter::{GlyphRemapper,subset};
use ttf_parser::{Face, Permissions, Tag, name_id};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Font
{
    raw: Vec<u8>,
    name: String,
    digest: String,
}

pub(super) struct Glyph
{
    pub(super) cid: u16,
    pub(super) gid: u16,
    pub(super) width: f32,
}

pub(super) struct Embedded
{
    pub(super) raw: Vec<u8>,
    pub(super) name: String,
    pub(super) glyphs: BTreeMap<String,Glyph>,
    pub(super) bbox: [f32;4],
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) cap_height: f32,
    pub(super) italic_angle: f32,
}

impl Font
{
    /// @brief 제품이나 출력 패키지에 시스템 글꼴 원본을 따로 복제하지 않고 해당 문서에 임베딩한다.
    pub(super) fn load() -> Result<Self>
    {
        let path = std::env::var_os("TRACEWAVE_DRAWING_FONT").map(PathBuf::from).or_else(default_path)
            .ok_or(Error::Unsupported("PDF 도면에 임베딩을 허용한 한글 TrueType 글꼴을 연결하십시오."))?;
        let raw = read_limited(&path,FILE_LIMIT)?;
        let face = face(&raw)?;
        let name = face.names().into_iter().filter(|name| name.name_id == name_id::POST_SCRIPT_NAME)
            .filter_map(|name| name.to_string()).find(|name| {
                !name.is_empty() && name.len() <= 96 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte,b'-'|b'_'))
            }).ok_or(Error::Unsupported("PDF 글꼴의 안정 PostScript 이름을 읽을 수 없습니다."))?;
        let digest = sha256(&raw);
        Ok(Self {raw,name,digest})
    }

    pub(super) fn identity(&self) -> Value
    {
        json!({"sha256":self.digest,"postscript_name":self.name})
    }

    pub(super) fn check_text(&self, pages: &[Value]) -> Result<()>
    {
        collect(&face(&self.raw)?,pages).map(|_| ())
    }

    pub(super) fn embed(&self, pages: &[Value]) -> Result<Embedded>
    {
        let face = face(&self.raw)?;
        let mut glyphs = collect(&face,pages)?;
        let subset_allowed = face.is_subsetting_allowed();
        let mut name = self.name.clone();
        let mut remapper = GlyphRemapper::new();
        let raw = if subset_allowed
        {
            for glyph in glyphs.values_mut()
            {
                glyph.gid = remapper.remap(glyph.gid);
            }
            let raw = subset(&self.raw,0,&remapper).map_err(|_| Error::Unsupported("PDF의 사용할 TrueType 글리프를 부분 임베딩할 수 없습니다."))?;
            let prefix = sha256(&raw).bytes().take(6).map(|byte| char::from(b'A'+byte%26)).collect::<String>();
            name = format!("{prefix}+{name}");
            raw
        }
        else
        {
            self.raw.clone()
        };
        let ratio = 1000.0/f32::from(face.units_per_em());
        let bbox = face.global_bounding_box();
        Ok(Embedded {raw,name,glyphs,
            bbox:[bbox.x_min,bbox.y_min,bbox.x_max,bbox.y_max].map(|value| f32::from(value)*ratio),
            ascent:f32::from(face.ascender())*ratio,descent:f32::from(face.descender())*ratio,
            cap_height:f32::from(face.capital_height().unwrap_or(face.ascender()))*ratio,italic_angle:face.italic_angle()})
    }
}

impl Embedded
{
    /// @brief 페이지 문자열의 실제 CID 바이트와 천분율 전진 폭을 반환한다.
    pub(super) fn encode(&self, text: &str) -> Result<(Vec<u8>,f64)>
    {
        let mut codes = Vec::with_capacity(text.len()*2);
        let mut width = 0.0;
        for raw in text.graphemes(true)
        {
            let glyph = self.glyphs.get(raw).ok_or(Error::Integrity("PDF 주석과 고정 글리프 목록이 다릅니다."))?;
            codes.extend_from_slice(&glyph.cid.to_be_bytes());
            width += f64::from(glyph.width);
        }
        Ok((codes,width))
    }
}

fn collect(face: &Face<'_>, pages: &[Value]) -> Result<BTreeMap<String,Glyph>>
{
    let mut glyphs = BTreeMap::new();
    let ratio = 1000.0/f32::from(face.units_per_em());
    for page in pages
    {
        for item in rows(&page["primitives"])?.iter().filter(|item| item["kind"] == "text")
        {
            let text = item["text"].as_str().ok_or(Error::Integrity("PDF 주석의 원래 문자열이 없습니다."))?;
            for raw in text.graphemes(true)
            {
                if glyphs.contains_key(raw)
                {
                    continue;
                }
                let mut scalars = raw.nfc();
                let scalar = scalars.next().ok_or(Error::Integrity("PDF에 빈 문자를 기입할 수 없습니다."))?;
                if scalar.is_control() || scalars.next().is_some()
                {
                    return Err(Error::Unsupported("선택한 PDF 글꼴 경로에서 해당 복합 주석 문자를 표시할 수 없습니다."));
                }
                let gid = face.glyph_index(scalar).filter(|gid| gid.0 != 0)
                    .ok_or(Error::Unsupported("선택한 TrueType 글꼴에 PDF 도면 원문의 글리프가 없습니다."))?;
                let advance = face.glyph_hor_advance(gid).ok_or(Error::Integrity("PDF 글리프의 전진 폭이 없습니다."))?;
                let cid = u16::try_from(glyphs.len()+1).map_err(|_| Error::Resource("PDF 도면의 문자 종류가 상한을 초과했습니다."))?;
                glyphs.insert(raw.to_owned(),Glyph {cid,gid:gid.0,width:f32::from(advance)*ratio});
            }
        }
    }
    if glyphs.is_empty()
    {
        return Err(Error::Integrity("PDF 도면의 글꼴에 연결할 원래 주석이 없습니다."));
    }
    Ok(glyphs)
}

fn face(raw: &[u8]) -> Result<Face<'_>>
{
    let face = Face::parse(raw,0).map_err(|_| Error::Unsupported("PDF 도면에 사용할 TrueType 글꼴을 읽을 수 없습니다."))?;
    if raw.starts_with(b"ttcf") || face.tables().glyf.is_none() || face.raw_face().table(Tag::from_bytes(b"fvar")).is_some()
    {
        return Err(Error::Unsupported("PDF 도면은 고정 TrueType 글꼴 한 개의 윤곽선을 사용합니다."));
    }
    if !matches!(face.permissions(),Some(Permissions::Editable | Permissions::Installable)) || !face.is_outline_embedding_allowed()
    {
        return Err(Error::Unsupported("PDF 도면에는 편집 또는 설치 가능 임베딩을 허용한 글꼴이 필요합니다."));
    }
    Ok(face)
}

fn default_path() -> Option<PathBuf>
{
    #[cfg(windows)]
    {
        std::env::var_os("SystemRoot").map(PathBuf::from).map(|root| root.join("Fonts").join("malgun.ttf"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}
