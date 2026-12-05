//! @brief 대용량 원문의 스트리밍 복사와 요청한 블록의 봉인 검증을 담당한다.

use crate::{Error, Result, archive::valid_digest};
use hdf5_pure::{FormatError, Source};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs::{self,File,OpenOptions};
use std::io::{Read,Seek,SeekFrom,Write};
use std::path::Path;
use std::sync::{Arc,Mutex};

pub(super) const BLOCK: usize = 1024 * 1024;
const CACHE_BLOCKS: usize = 8;
const MAX_READ: usize = 16 * BLOCK;

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Index
{
    pub bytes: u64,
    pub sha256: String,
    pub blocks: Vec<String>,
}

impl Index
{
    /// @brief 메모리에 한 블록만 유지하며 복사 길이, 전체 해시와 블록 해시를 계산한다.
    pub fn copy(input: &mut impl Read, output: &mut impl Write, length: u64) -> Result<Self>
    {
        let mut whole = Sha256::new();
        let mut blocks = Vec::new();
        let mut remaining = length;
        let mut buffer = vec![0;BLOCK];
        while remaining != 0
        {
            let count = remaining.min(BLOCK as u64) as usize;
            let block = &mut buffer[..count];
            input.read_exact(block).map_err(sealed_io)?;
            output.write_all(block)?;
            whole.update(&*block);
            blocks.push(format!("{:x}",Sha256::digest(block)));
            remaining -= count as u64;
        }
        if input.read(&mut buffer[..1])? != 0
        {
            return Err(Error::Integrity("대용량 결과의 실제 길이가 접수한 길이와 다릅니다."));
        }
        Ok(Self {bytes:length,sha256:format!("{:x}",whole.finalize()),blocks})
    }

    fn check(&self, length: u64) -> Result<()>
    {
        if self.bytes != length || !valid_digest(&self.sha256)
            || u64::try_from(self.blocks.len()).ok() != Some(length.div_ceil(BLOCK as u64))
            || self.blocks.iter().any(|digest| !valid_digest(digest))
        {
            return Err(Error::Integrity("대용량 결과의 길이와 봉인 블록 목록이 다릅니다."));
        }
        Ok(())
    }
}

/// @brief 링크와 재분석 지점이 없고 독립된 원문 파일의 열린 핸들만 사용한다.
pub(super) fn regular_file(path: &Path) -> Result<(File,u64)>
{
    let before = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound
        {
            Error::MissingArtifact("수신한 대용량 결과 원문이 없습니다.")
        }
        else
        {
            error.into()
        }
    })?;
    if !before.file_type().is_file() || path.canonicalize()? != path
    {
        return Err(Error::Integrity("대용량 결과는 링크가 없는 독립 일반 파일이어야 합니다."));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    if !actual.is_file() || actual.len() != before.len() || !independent(&file,&before,&actual)?
    {
        return Err(Error::Integrity("대용량 결과 파일의 열린 핸들이 원래 독립 파일과 다릅니다."));
    }
    Ok((file,actual.len()))
}

#[cfg(unix)]
fn independent(_: &File, before: &fs::Metadata, actual: &fs::Metadata) -> Result<bool>
{
    use std::os::unix::fs::MetadataExt;
    Ok(before.dev() == actual.dev() && before.ino() == actual.ino() && before.nlink() == 1 && actual.nlink() == 1)
}

#[cfg(windows)]
fn independent(file: &File, before: &fs::Metadata, actual: &fs::Metadata) -> Result<bool>
{
    use std::os::windows::{fs::MetadataExt,io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION,FILE_ATTRIBUTE_REPARSE_POINT,GetFileInformationByHandle,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: 열린 File 핸들과 Windows가 채우는 고정 크기 출력 메모리는 호출 동안 유효하다.
    if unsafe {GetFileInformationByHandle(file.as_raw_handle(),info.as_mut_ptr())} == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: 성공한 Windows 호출이 출력 구조체 전체를 초기화했다.
    let info = unsafe {info.assume_init()};
    Ok(info.nNumberOfLinks == 1 && (before.file_attributes() | actual.file_attributes() | info.dwFileAttributes)
        & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

fn sealed_io(error: std::io::Error) -> Error
{
    if error.kind() == std::io::ErrorKind::UnexpectedEof
    {
        Error::Integrity("대용량 결과의 길이가 봉인한 길이보다 짧습니다.")
    }
    else
    {
        error.into()
    }
}

struct Reader
{
    file: File,
    cache: VecDeque<(u64,Vec<u8>)>,
}

/// @brief HDF5 파서는 해시를 대조한 1 MiB 블록만 읽고 8 MiB 캐시를 사용한다.
#[derive(Clone)]
pub(super) struct IndexedSource
{
    length: u64,
    index: Arc<Index>,
    reader: Arc<Mutex<Reader>>,
}

impl IndexedSource
{
    pub fn new(file: File,length: u64,index: Index) -> Result<Self>
    {
        index.check(length)?;
        Ok(Self {length,index:Arc::new(index),reader:Arc::new(Mutex::new(Reader {file,cache:VecDeque::new()}))})
    }

    fn read_checked(&self, offset: u64, buffer: &mut [u8]) -> std::result::Result<(),FormatError>
    {
        if buffer.len() > MAX_READ
        {
            return Err(FormatError::Source("HDF5 단일 읽기는 16 MiB를 초과할 수 없습니다.".to_owned()));
        }
        let Some(end) = offset.checked_add(buffer.len() as u64).filter(|end| *end <= self.length) else
        {
            return Err(FormatError::Source("HDF5 읽기 범위가 봉인 파일을 벗어났습니다.".to_owned()));
        };
        let mut reader = self.reader.lock().map_err(|_| FormatError::Source("HDF5 블록 잠금이 손상되었습니다.".to_owned()))?;
        let mut position = offset;
        while position < end
        {
            let block_id = position / BLOCK as u64;
            let start = block_id * BLOCK as u64;
            let block = if let Some(index) = reader.cache.iter().position(|(key,_)| *key == block_id)
            {
                reader.cache.remove(index).expect("캐시에 찾은 블록이 있습니다.").1
            }
            else
            {
                let size = (self.length-start).min(BLOCK as u64) as usize;
                let mut raw = vec![0;size];
                reader.file.seek(SeekFrom::Start(start)).and_then(|_| reader.file.read_exact(&mut raw))
                    .map_err(|error| FormatError::Source(error.to_string()))?;
                if self.index.blocks[block_id as usize] != format!("{:x}",Sha256::digest(&raw))
                {
                    return Err(FormatError::Source("대용량 결과의 읽기 블록 해시가 다릅니다.".to_owned()));
                }
                raw
            };
            let within = (position-start) as usize;
            let count = (block.len()-within).min((end-position) as usize);
            let target = (position-offset) as usize;
            buffer[target..target+count].copy_from_slice(&block[within..within+count]);
            reader.cache.push_back((block_id,block));
            if reader.cache.len() > CACHE_BLOCKS
            {
                reader.cache.pop_front();
            }
            position += count as u64;
        }
        Ok(())
    }
}

impl Source for IndexedSource
{
    fn len(&self) -> u64
    {
        self.length
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> std::result::Result<(),FormatError>
    {
        self.read_checked(offset,buffer)
    }

    fn read_exact_at(&self, offset: u64, length: usize) -> std::result::Result<Vec<u8>,FormatError>
    {
        if length > MAX_READ || offset.checked_add(length as u64).is_none_or(|end| end > self.length)
        {
            return Err(FormatError::Source("HDF5 읽기 요청이 파일 또는 단일 읽기 상한을 벗어났습니다.".to_owned()));
        }
        let mut buffer = vec![0;length];
        self.read_checked(offset,&mut buffer)?;
        Ok(buffer)
    }
}
