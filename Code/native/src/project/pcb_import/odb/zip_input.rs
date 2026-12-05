//! @brief ODB++ ZIP을 디스크에 풀지 않고 파일 목록, 길이와 CRC를 검증한다.

use crate::{Error,Result};
use std::collections::{BTreeMap,BTreeSet};
use std::io::{self,Cursor,Read};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;
use zip::{CompressionMethod,ZipArchive};

const MAX_MEMBERS: usize = 4096;
const MAX_EXPANDED: u64 = 64 * 1024 * 1024;
const MAX_TEXT: u64 = 4 * 1024 * 1024;
const BAD_ZIP: Error = Error::Schema("ODB++ ZIP 또는 제조 텍스트를 읽을 수 없습니다.");
const ZIP_LIMIT: Error = Error::Resource("ODB++ ZIP의 경로, 멤버 수 또는 확장 크기가 유효하지 않습니다.");

pub(super) struct Archive<'a>
{
    zip: ZipArchive<Cursor<&'a [u8]>>,
    files: BTreeMap<String,usize>,
}

impl<'a> Archive<'a>
{
    /// @brief 공유 보존 ZIP 검사와 같은 원래 항목 수를 먼저 대조해 중복과 상한을 검사한다.
    pub(super) fn open(raw: &'a [u8]) -> Result<Self>
    {
        let count = crate::archive::central_entry_count(raw,1..=MAX_MEMBERS).map_err(|error| match error {
            Error::Resource(_) => ZIP_LIMIT,
            _ => BAD_ZIP,
        })?;
        let mut zip = ZipArchive::new(Cursor::new(raw)).map_err(|_| BAD_ZIP)?;
        if zip.len() != count
        {
            return Err(ZIP_LIMIT);
        }
        let mut aliases = BTreeSet::new();
        let mut file_keys = BTreeSet::new();
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        for index in 0..count
        {
            let entry = zip.by_index_raw(index).map_err(|_| BAD_ZIP)?;
            let directory = entry.is_dir();
            let name = entry.name().strip_suffix('/').filter(|_| directory).unwrap_or(entry.name());
            crate::archive::validate_path(name).map_err(|_| ZIP_LIMIT)?;
            let key = filesystem_key(name);
            if !aliases.insert(key.clone()) || entry.is_symlink() || entry.encrypted()
                || !matches!(entry.compression(),CompressionMethod::Stored | CompressionMethod::Deflated)
            {
                return Err(ZIP_LIMIT);
            }
            let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
            if directory
            {
                if !matches!(kind,0 | 0o040000) || entry.size() != 0
                {
                    return Err(ZIP_LIMIT);
                }
                continue;
            }
            if !matches!(kind,0 | 0o100000)
            {
                return Err(ZIP_LIMIT);
            }
            total = total.checked_add(entry.size()).filter(|size| *size <= MAX_EXPANDED).ok_or(ZIP_LIMIT)?;
            file_keys.insert(key);
            files.insert(name.to_owned(),index);
        }
        for name in &aliases
        {
            let mut ancestor = name.as_str();
            while let Some((parent,_)) = ancestor.rsplit_once('/')
            {
                if file_keys.contains(parent)
                {
                    return Err(ZIP_LIMIT);
                }
                ancestor = parent;
            }
        }
        let mut archive = Self {zip,files};
        archive.verify_expansion()?;
        Ok(archive)
    }

    pub(super) fn names(&self) -> impl Iterator<Item=&str>
    {
        self.files.keys().map(String::as_str)
    }

    pub(super) fn has(&self, name: &str) -> bool
    {
        self.files.contains_key(name)
    }

    /// @brief 명시한 소유 멤버만 정확한 길이로 읽고 UTF-8 제조 텍스트를 반환한다.
    pub(super) fn read_text(&mut self, name: &str) -> Result<String>
    {
        let index = *self.files.get(name).ok_or(Error::Schema("ODB++에서 지정한 제조 텍스트 멤버가 없습니다."))?;
        let mut entry = self.zip.by_index(index).map_err(|_| BAD_ZIP)?;
        let length = entry.size();
        if length > MAX_TEXT
        {
            return Err(Error::Resource("ODB++ 프로파일 또는 매트릭스의 크기 한도를 초과했습니다."));
        }
        let mut bytes = Vec::with_capacity(length as usize);
        entry.by_ref().take(length+1).read_to_end(&mut bytes).map_err(|_| BAD_ZIP)?;
        if bytes.len() as u64 != length
        {
            return Err(BAD_ZIP);
        }
        String::from_utf8(bytes).map_err(|_| BAD_ZIP)
    }

    /// @brief 실제 펼친 길이와 CRC를 스트림에서 확인하고 어떤 멤버도 디스크에 작성하지 않는다.
    fn verify_expansion(&mut self) -> Result<()>
    {
        for index in self.files.values().copied()
        {
            let mut entry = self.zip.by_index(index).map_err(|_| BAD_ZIP)?;
            let length = entry.size();
            let observed = io::copy(&mut entry.by_ref().take(length+1),&mut io::sink()).map_err(|_| BAD_ZIP)?;
            if observed != length
            {
                return Err(BAD_ZIP);
            }
        }
        Ok(())
    }
}

fn filesystem_key(name: &str) -> String
{
    name.nfc().case_fold().collect()
}
