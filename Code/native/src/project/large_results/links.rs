//! @brief HDF5 열거가 숨기는 링크와 별칭을 봉인 원문의 객체 헤더에서 확인한다.

use crate::{Error,Result};
use hdf5_pure::{MessageType,Source,Superblock};
use std::collections::BTreeSet;

const MAX_OBJECTS: usize = 128;
const MAX_HEADER: usize = 1024 * 1024;
const FORMAT: Error = Error::Integrity("외부 HDF5 객체 목록의 원본 구조를 확인할 수 없습니다.");
const LINK: Error = Error::Unsupported("외부 결과의 HDF5 soft/external 링크와 객체 별칭은 지원하지 않습니다.");

pub(super) fn audit(source: &impl Source, superblock: &Superblock) -> Result<()>
{
    let width = Width {offset:usize::from(superblock.offset_size),length:usize::from(superblock.length_size)};
    let mut pending = vec![superblock.root_group_address];
    let mut seen = BTreeSet::new();
    while let Some(address) = pending.pop()
    {
        if !seen.insert(address)
        {
            return Err(LINK);
        }
        if seen.len() > MAX_OBJECTS
        {
            return Err(Error::Resource("대용량 외부 결과의 HDF5 객체 목록이 상한을 초과했습니다."));
        }
        header(source,address,width,&mut pending)?;
    }
    Ok(())
}

#[derive(Clone,Copy)]
struct Width
{
    offset: usize,
    length: usize,
}

fn header(source: &impl Source,address: u64,width: Width,pending: &mut Vec<u64>) -> Result<()>
{
    let head = read(source,address,32)?;
    let latest = head.starts_with(b"OHDR");
    let (start,size,prefix) = if latest
    {
        let flags = head[5];
        let size_field = 1usize << (flags & 3);
        let start = 6+16*usize::from(flags & 0x20 != 0)+4*usize::from(flags & 0x10 != 0);
        (start+size_field,number(&head,start,size_field)? as usize,4+2*usize::from(flags & 4 != 0))
    }
    else
    {
        if head[0] != 1
        {
            return Err(FORMAT);
        }
        (16,number(&head,8,4)? as usize,8)
    };
    let mut chunks = vec![read(source,address.checked_add(start as u64).ok_or(FORMAT)?,size)?];
    let mut visited = BTreeSet::new();
    while let Some(chunk) = chunks.pop()
    {
        let mut remaining = chunk.as_slice();
        while remaining.len() >= prefix
        {
            let (kind,size) = if latest
            {
                (u16::from(remaining[0]),number(remaining,1,2)? as usize)
            }
            else
            {
                (number(remaining,0,2)? as u16,number(remaining,2,2)? as usize)
            };
            let content = segment(remaining,prefix,size)?;
            remaining = &remaining[prefix+size..];
            match MessageType::from(kind)
            {
                MessageType::LINK => pending.push(direct_link(content,width)?),
                MessageType::LINK_INFO =>
                {
                    let flags = *content.get(1).ok_or(FORMAT)?;
                    let start = 2+8*usize::from(flags & 1 != 0);
                    if !segment(content,start,width.offset)?.iter().all(|byte| *byte == 0xff)
                    {
                        dense(source,number(content,start,width.offset)?,number(content,start+width.offset,width.offset)?,
                            width,pending)?;
                    }
                }
                MessageType::SYMBOL_TABLE => symbols(source,number(content,0,width.offset)?,width,pending)?,
                MessageType::OBJECT_HEADER_CONTINUATION =>
                {
                    let address = number(content,0,width.offset)?;
                    let size = number(content,width.offset,width.length)?;
                    if visited.len() == MAX_OBJECTS || !visited.insert(address)
                    {
                        return Err(FORMAT);
                    }
                    let mut continuation = read(source,address,size.try_into().map_err(|_| FORMAT)?)?;
                    if latest
                    {
                        if !continuation.starts_with(b"OCHK") || continuation.len() < 8
                        {
                            return Err(FORMAT);
                        }
                        continuation.truncate(continuation.len()-4);
                        continuation.drain(..4);
                    }
                    chunks.push(continuation);
                }
                _ => (),
            }
        }
        if pending.len() > MAX_OBJECTS
        {
            return Err(Error::Resource("외부 HDF5 그룹의 항목 수가 상한을 초과했습니다."));
        }
    }
    Ok(())
}

fn direct_link(content: &[u8],width: Width) -> Result<u64>
{
    if content.first() != Some(&1)
    {
        return Err(FORMAT);
    }
    let flags = *content.get(1).ok_or(FORMAT)?;
    let has_type = flags & 8 != 0;
    if has_type && content.get(2) != Some(&0)
    {
        return Err(LINK);
    }
    let position = 2+usize::from(has_type)+8*usize::from(flags & 4 != 0)+usize::from(flags & 16 != 0);
    let name_width = 1usize << (flags & 3);
    let name_size = usize::try_from(number(content,position,name_width)?).map_err(|_| FORMAT)?;
    let target = position.checked_add(name_width).and_then(|address| address.checked_add(name_size)).ok_or(FORMAT)?;
    number(content,target,width.offset)
}

fn symbols(source: &impl Source,root: u64,width: Width,pending: &mut Vec<u64>) -> Result<()>
{
    let mut nodes = vec![root];
    let mut visited = BTreeSet::new();
    while let Some(address) = nodes.pop()
    {
        if !visited.insert(address) || visited.len() > MAX_OBJECTS
        {
            return Err(FORMAT);
        }
        let head = read(source,address,8)?;
        if !head.starts_with(b"TREE\0")
        {
            return Err(FORMAT);
        }
        let count = number(&head,6,2)? as usize;
        if count > MAX_OBJECTS
        {
            return Err(Error::Resource("외부 HDF5 심볼 목록의 항목 수가 상한을 초과했습니다."));
        }
        let position = 8+2*width.offset;
        let stride = width.offset+width.length;
        let row = read(source,address.checked_add(position as u64).ok_or(FORMAT)?,count*stride+width.length)?;
        for index in 0..count
        {
            let child = number(&row,index*stride+width.length,width.offset)?;
            if head[5] != 0
            {
                nodes.push(child);
                continue;
            }
            let leaf = read(source,child,8)?;
            if !leaf.starts_with(b"SNOD\x01")
            {
                return Err(FORMAT);
            }
            let count = number(&leaf,6,2)? as usize;
            if count > MAX_OBJECTS || pending.len()+count > MAX_OBJECTS
            {
                return Err(Error::Resource("외부 HDF5 심볼의 링크 수가 상한을 초과했습니다."));
            }
            let entry_size = 2*width.offset+24;
            let entries = read(source,child.checked_add(8).ok_or(FORMAT)?,count*entry_size)?;
            for row in entries.chunks_exact(entry_size)
            {
                if number(row,2*width.offset,4)? > 1
                {
                    return Err(LINK);
                }
                pending.push(number(row,width.offset,width.offset)?);
            }
        }
    }
    Ok(())
}

/// @brief 고정 외부 결과의 작은 이름 인덱스에서 숨은 링크를 포함한 실제 항목을 읽는다.
fn dense(source: &impl Source,heap: u64,tree: u64,width: Width,pending: &mut Vec<u64>) -> Result<()>
{
    let index = read(source,tree,22+width.offset+width.length)?;
    if !index.starts_with(b"BTHD\0\x05")
    {
        return Err(FORMAT);
    }
    let count = number(&index,18+width.offset,width.length)? as usize;
    if count == 0
    {
        return Ok(());
    }
    if count > MAX_OBJECTS || pending.len()+count > MAX_OBJECTS
    {
        return Err(Error::Resource("외부 HDF5 이름 인덱스의 링크 수가 상한을 초과했습니다."));
    }
    if number(&index,12,2)? != 0 || number(&index,16+width.offset,2)? as usize != count
    {
        return Err(Error::Unsupported("외부 결과의 여러 층 HDF5 그룹 인덱스는 지원하지 않습니다."));
    }
    let record_size = number(&index,10,2)? as usize;
    let root = number(&index,16,width.offset)?;
    let leaf = read(source,root,6+record_size*count)?;
    if !leaf.starts_with(b"BTLF\0\x05")
    {
        return Err(FORMAT);
    }
    let header = read(source,heap,22+12*width.length+3*width.offset)?;
    if !header.starts_with(b"FRHP\0") || number(&header,7,2)? != 0
    {
        return Err(Error::Unsupported("외부 결과의 필터 처리된 HDF5 그룹 인덱스는 지원하지 않습니다."));
    }
    let geometry = 14+10*width.length+2*width.offset;
    let block_size = number(&header,geometry+2,width.length)?;
    let offset_bits = number(&header,geometry+2+2*width.length,2)? as u32;
    let root_pointer = geometry+6+2*width.length;
    let direct = number(&header,root_pointer,width.offset)?;
    if number(&header,root_pointer+width.offset,2)? != 0
    {
        return Err(Error::Unsupported("외부 결과의 분할 HDF5 그룹 이름 저장소는 지원하지 않습니다."));
    }
    let heap_id = number(&header,5,2)? as usize;
    if !(2..=9).contains(&heap_id) || offset_bits == 0 || offset_bits as usize >= 8*(heap_id-1) || record_size != 4+heap_id
    {
        return Err(FORMAT);
    }
    for row in leaf[6..].chunks_exact(record_size)
    {
        let id = &row[4..];
        if id[0] & 0xf0 != 0
        {
            return Err(Error::Unsupported("외부 결과의 그룹에 지원하지 않는 HDF5 이름 레코드가 있습니다."));
        }
        let packed = number(id,1,heap_id-1)?;
        let offset = packed & ((1u64<<offset_bits)-1);
        let size = packed >> offset_bits;
        if offset.checked_add(size).is_none_or(|end| end>block_size) || size>1024
        {
            return Err(FORMAT);
        }
        let link = read(source,direct.checked_add(offset).ok_or(FORMAT)?,size as usize)?;
        pending.push(direct_link(&link,width)?);
    }
    Ok(())
}

fn read(source: &impl Source, address: u64, size: usize) -> Result<Vec<u8>>
{
    if size > MAX_HEADER
    {
        return Err(Error::Resource("외부 HDF5 메타데이터 읽기가 1 MiB 상한을 초과했습니다."));
    }
    source.read_exact_at(address,size).map_err(|_| FORMAT)
}

fn segment(raw: &[u8], start: usize, length: usize) -> Result<&[u8]>
{
    raw.get(start..start.checked_add(length).ok_or(FORMAT)?).ok_or(FORMAT)
}

fn number(raw: &[u8], start: usize, width: usize) -> Result<u64>
{
    let mut bytes = [0;8];
    bytes.get_mut(..width).ok_or(FORMAT)?.copy_from_slice(segment(raw,start,width)?);
    Ok(u64::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn extra_external_link_is_rejected_before_group_listing()
    {
        // HDF5의 일반 열거에 안 보이는 외부 링크도 압축 그룹의 원래 링크 검사에서 걸린다.
        let width = Width {offset:8,length:8};
        let hard = [1,0,1,b'x',48,0,0,0,0,0,0,0];
        assert_eq!(direct_link(&hard,width).unwrap(),48);
        let external = [1,8,64,1,b'z'];
        assert!(matches!(direct_link(&external,width),Err(Error::Unsupported(_))));
    }
}
