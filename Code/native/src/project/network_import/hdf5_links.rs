//! @brief 루트의 모든 직접 링크 수를 확인한다.
//! @details hdf5-pure의 그룹 열거에서 숨겨지는 soft/external 링크가 고정 배열 사이에 들어가지 않게 한다.

use hdf5_pure::{MessageType, Superblock};
use std::collections::BTreeSet;

pub(super) const REQUIRED_DATASETS: usize = 11;

/// @brief 심볼 테이블이나 헤더 메시지, 이름 인덱스가 기록한 링크 수를 읽는다.
pub(super) fn root_count(raw: &[u8], block: &Superblock) -> Option<usize>
{
    let offsets = usize::from(block.offset_size);
    let lengths = usize::from(block.length_size);
    let root = raw.get(usize::try_from(block.root_group_address).ok()?..)?;
    let version_two = root.starts_with(b"OHDR");
    let (start, size, prefix) = if version_two
    {
        let flags = *root.get(5)?;
        let width = 1 << (flags & 3);
        let start = 6 + 16 * usize::from(flags & 0x20 != 0) + 4 * usize::from(flags & 0x10 != 0);
        (start + width, number(root, start, width)?, 4 + 2 * usize::from(flags & 4 != 0))
    }
    else
    {
        if root.first() != Some(&1)
        {
            return None;
        }
        (16, number(root, 8, 4)?, 8)
    };
    let mut remaining = vec![segment(root, start, size)?];
    let mut visited = BTreeSet::new();
    let mut compact = 0_usize;
    let mut indexed = None;
    while let Some(mut chunk) = remaining.pop()
    {
        while chunk.len() >= prefix
        {
            let (kind, size) = if version_two
            {
                (u16::from(chunk[0]), number(chunk, 1, 2)?)
            }
            else
            {
                (u16::from_le_bytes([chunk[0], chunk[1]]), number(chunk, 2, 2)?)
            };
            let field = segment(chunk, prefix, size)?;
            chunk = chunk.get(prefix + size..)?;
            match MessageType::from(kind)
            {
                MessageType::LINK_INFO =>
                {
                    let position = 2 + 8 * usize::from(*field.get(1)? & 1 != 0);
                    let address = segment(field, position, offsets)?;
                    if address.iter().any(|byte| *byte != 0xff)
                    {
                        let index = raw.get(number(field, position + offsets, offsets)?..)?;
                        if !index.starts_with(b"BTHD\0\x05") || indexed.is_some()
                        {
                            return None;
                        }
                        indexed = Some(number(index, 18 + offsets, lengths)?);
                    }
                }
                MessageType::LINK => compact += 1,
                MessageType::OBJECT_HEADER_CONTINUATION =>
                {
                    let address = number(field, 0, offsets)?;
                    let size = number(field, offsets, lengths)?;
                    if visited.len() == 256 || !visited.insert(address)
                    {
                        return None;
                    }
                    let next = segment(raw, address, size)?;
                    if version_two
                    {
                        if !next.starts_with(b"OCHK")
                        {
                            return None;
                        }
                        remaining.push(segment(next, 4, size.checked_sub(8)?)?);
                    }
                    else
                    {
                        remaining.push(next);
                    }
                }
                MessageType::SYMBOL_TABLE =>
                {
                    if indexed.is_some()
                    {
                        return None;
                    }
                    indexed = Some(symbol_count(raw, number(field, 0, offsets)?, offsets, lengths)?);
                }
                _ => {}
            }
        }
    }
    compact.checked_add(indexed.unwrap_or(0))
}

/// @brief 기존 HDF5 심볼 인덱스에서 11개 이내의 직접 데이터 링크만 센다.
fn symbol_count(raw: &[u8], root: usize, offsets: usize, lengths: usize) -> Option<usize>
{
    let mut stack = vec![root];
    let mut visited = BTreeSet::new();
    let mut total = 0;
    while let Some(address) = stack.pop()
    {
        if visited.len() == 32 || !visited.insert(address)
        {
            return None;
        }
        let node = raw.get(address..)?;
        if !node.starts_with(b"TREE\0")
        {
            return None;
        }
        let children = number(node, 6, 2)?;
        if children > REQUIRED_DATASETS
        {
            return None;
        }
        for child in 0..children
        {
            let position = 8 + 2 * offsets + lengths + child * (lengths + offsets);
            let child = number(node, position, offsets)?;
            if node[5] != 0
            {
                stack.push(child);
                continue;
            }
            let leaf = raw.get(child..)?;
            if !leaf.starts_with(b"SNOD\x01")
            {
                return None;
            }
            let entries = number(leaf, 6, 2)?;
            total += entries;
            if total > REQUIRED_DATASETS
            {
                return Some(total);
            }
            for entry in 0..entries
            {
                let cache = 8 + entry * (2 * offsets + 24) + 2 * offsets;
                if number(leaf, cache, 4)? != 0
                {
                    return None;
                }
            }
        }
    }
    Some(total)
}

fn segment(raw: &[u8], start: usize, length: usize) -> Option<&[u8]>
{
    raw.get(start..start.checked_add(length)?)
}

fn number(raw: &[u8], start: usize, width: usize) -> Option<usize>
{
    let mut encoded = [0; 8];
    encoded.get_mut(..width)?.copy_from_slice(segment(raw, start, width)?);
    usize::try_from(u64::from_le_bytes(encoded)).ok()
}
