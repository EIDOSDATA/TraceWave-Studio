//! @brief 실제 DXF 상세 삽입·확장 사전·공간 필터를 고정 도면과 대조한다.

use super::{Cursor, MISMATCH, Result, Tag, Value, close, dxf, need, same_point};
use std::collections::BTreeMap;

struct Block<'a>
{
    owner: &'a str,
    content: &'a [Tag<'a>],
}

pub(super) struct Clipped<'a>
{
    blocks: BTreeMap<&'a str,Block<'a>>,
    objects: BTreeMap<&'a str,(&'a str,&'a [Tag<'a>])>,
}

impl<'a> Clipped<'a>
{
    /// @brief 상세 블록의 표 레코드와 실제 정의를 읽고 객체 참조를 분리한다.
    pub(super) fn read(tables: &'a [Tag<'a>], blocks: &'a [Tag<'a>], objects: &'a [Tag<'a>]) -> Result<Self>
    {
        let mut records = BTreeMap::new();
        for tags in tables.split(|tag| tag.0 == 0).filter(|tags| tags.contains(&(100,"AcDbBlockTableRecord")))
        {
            let handle = field(tags,5)?;
            let name = field(tags,2)?;
            need(records.insert(name,handle).is_none())?;
        }
        let mut output = BTreeMap::new();
        let mut blocks = Cursor::new(blocks);
        while !blocks.tags.is_empty()
        {
            let (kind,tags) = blocks.record()?;
            need(kind == "BLOCK")?;
            let mut begin = Cursor::new(tags);
            valid_handle(begin.take(5)?)?;
            let owner = begin.take(330)?;
            begin.literal(100,"AcDbEntity")?;
            begin.literal(8,"0")?;
            begin.literal(100,"AcDbBlockBegin")?;
            let name = begin.take(2)?;
            need(records.remove(name) == Some(owner))?;
            begin.literal(70,"0")?;
            need(begin.flat(10)? == [0.0,0.0])?;
            begin.literal(3,name)?;
            begin.literal(1,"")?;
            need(begin.tags.is_empty())?;
            let end = blocks.tags.iter().position(|tag| *tag == (0,"ENDBLK")).ok_or(MISMATCH)?;
            let (content,following) = blocks.tags.split_at(end);
            blocks.tags = following;
            let (_,tags) = blocks.record()?;
            let mut end = Cursor::new(tags);
            valid_handle(end.take(5)?)?;
            end.literal(330,owner)?;
            end.literal(100,"AcDbEntity")?;
            end.literal(8,"0")?;
            end.literal(100,"AcDbBlockEnd")?;
            need(end.tags.is_empty())?;
            if matches!(name,"*Model_Space" | "*Paper_Space")
            {
                need(content.is_empty())?;
            }
            else
            {
                need(output.insert(name,Block {owner,content}).is_none())?;
            }
        }
        need(records.is_empty())?;
        let mut objects = Cursor::new(objects);
        let (kind,root) = objects.record()?;
        need(kind == "DICTIONARY" && root.get(1..)==Some(&[(330,"0"),(100,"AcDbDictionary"),(280,"0"),(281,"1")]))?;
        valid_handle(field(root,5)?)?;
        let mut remaining = BTreeMap::new();
        while !objects.tags.is_empty()
        {
            let (kind,tags) = objects.record()?;
            let handle = field(tags,5)?;
            valid_handle(handle)?;
            need(remaining.insert(handle,(kind,tags)).is_none())?;
        }
        Ok(Self {blocks:output,objects:remaining})
    }

    /// @brief 숨은 변환 없는 INSERT, 전용 필터와 실제 상세 블록의 참조를 확인한다.
    pub(super) fn geometry(&mut self, model: &mut Cursor<'a>, item: &Value, index: usize, rectangle: &Value)
        -> Result<(Cursor<'a>,&'a str)>
    {
        let (kind,tags) = model.record()?;
        need(kind == "INSERT")?;
        let mut insert = Cursor::new(tags);
        let handle = insert.take(5)?;
        valid_handle(handle)?;
        insert.literal(102,"{ACAD_XDICTIONARY")?;
        let extension = insert.take(360)?;
        insert.literal(102,"}")?;
        insert.literal(330,dxf::MODEL)?;
        insert.literal(100,"AcDbEntity")?;
        need(insert.take(8)? == dxf::layer(item) && insert.take(420)?.parse::<u32>().ok() == Some(dxf::color(item)?))?;
        insert.literal(100,"AcDbBlockReference")?;
        let name = insert.take(2)?;
        need(name == format!("TW_CLIP_{index}") && insert.flat(10)? == [0.0,0.0] && insert.tags.is_empty())?;
        let block = self.blocks.remove(name).ok_or(MISMATCH)?;
        let filters = self.dictionary(extension,handle,"ACAD_FILTER")?;
        let spatial = self.dictionary(filters,extension,"SPATIAL")?;
        self.spatial(spatial,filters,rectangle)?;
        Ok((Cursor::new(block.content),block.owner))
    }

    pub(super) fn consumed(&self) -> bool
    {
        self.blocks.is_empty() && self.objects.is_empty()
    }

    fn dictionary(&mut self, identity: &str, owner: &str, key: &str) -> Result<&'a str>
    {
        let (kind,tags) = self.objects.remove(identity).ok_or(MISMATCH)?;
        need(kind == "DICTIONARY")?;
        let mut dictionary = Cursor::new(tags);
        dictionary.literal(5,identity)?;
        dictionary.literal(330,owner)?;
        dictionary.literal(100,"AcDbDictionary")?;
        dictionary.literal(280,"1")?;
        dictionary.literal(281,"1")?;
        dictionary.literal(3,key)?;
        let pointer = dictionary.take(350)?;
        need(dictionary.tags.is_empty())?;
        Ok(pointer)
    }

    fn spatial(&mut self, identity: &str, owner: &str, rectangle: &Value) -> Result<()>
    {
        let (kind,tags) = self.objects.remove(identity).ok_or(MISMATCH)?;
        need(kind == "SPATIAL_FILTER")?;
        let mut filter = Cursor::new(tags);
        filter.literal(5,identity)?;
        filter.literal(102,"{ACAD_REACTORS")?;
        filter.literal(330,owner)?;
        filter.literal(102,"}")?;
        filter.literal(330,owner)?;
        filter.literal(100,"AcDbFilter")?;
        filter.literal(100,"AcDbSpatialFilter")?;
        filter.literal(70,"2")?;
        let [x,y,w,h] = super::super::svg::box_mm(rectangle)?;
        need(same_point(filter.point(10)?,[x,y]) && same_point(filter.point(10)?,[x+w,y+h]))?;
        for (group,value) in [(210,0),(220,0),(230,1)]
        {
            need(filter.number(group)? == f64::from(value))?;
        }
        need(filter.flat(11)? == [0.0,0.0])?;
        filter.literal(71,"1")?;
        filter.literal(72,"0")?;
        filter.literal(73,"0")?;
        for index in 0..24
        {
            let expected = if matches!(index%12,0 | 5 | 10) {1.0} else {0.0};
            need(close(filter.number(40)?,expected))?;
        }
        need(filter.tags.is_empty())
    }
}

fn field<'a>(tags: &'a [Tag<'a>], group: u16) -> Result<&'a str>
{
    tags.iter().find_map(|&(code,value)| (code == group).then_some(value)).ok_or(MISMATCH)
}

fn valid_handle(handle: &str) -> Result<()>
{
    need(u32::from_str_radix(handle,16).is_ok_and(|handle| handle > 0))
}
