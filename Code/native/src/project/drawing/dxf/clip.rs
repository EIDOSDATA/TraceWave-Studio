//! @brief 기술 도면 상세 경계를 DXF 블록의 직사각형 공간 필터로 기록한다.

use super::{MODEL, Result, Value, Writer, color, layer};

pub(super) struct Clip
{
    pub index: usize,
    pub name: String,
    pub block: String,
    insert: String,
    extension: String,
    filters: String,
    spatial: String,
    rectangle: [f64;4],
}

impl Clip
{
    pub(super) fn new(writer: &mut Writer, index: usize, rectangle: &Value) -> Result<Self>
    {
        Ok(Self {index,name:format!("TW_CLIP_{index}"),block:writer.handle(),insert:writer.handle(),extension:writer.handle(),
            filters:writer.handle(),spatial:writer.handle(),rectangle:super::super::svg::box_mm(rectangle)?})
    }

    /// @brief 원본 좌표의 블록을 숨은 배율·회전 없이 모형 공간에 삽입한다.
    pub(super) fn insert(&self, writer: &mut Writer, item: &Value) -> Result<()>
    {
        writer.tag("INSERT");
        writer.pair(5,&self.insert);
        writer.pair(102,"{ACAD_XDICTIONARY");
        writer.pair(360,&self.extension);
        writer.pair(102,"}");
        writer.pair(330,MODEL);
        writer.pair(100,"AcDbEntity");
        writer.pair(8,layer(item));
        writer.pair(420,color(item)?);
        writer.pair(100,"AcDbBlockReference");
        writer.pair(2,&self.name);
        writer.flat_point(10,[0.0,0.0]);
        Ok(())
    }

    fn objects(&self, writer: &mut Writer)
    {
        dictionary(writer,&self.extension,&self.insert,true,Some(("ACAD_FILTER",&self.filters)));
        dictionary(writer,&self.filters,&self.extension,true,Some(("SPATIAL",&self.spatial)));
        writer.tag("SPATIAL_FILTER");
        writer.pair(5,&self.spatial);
        writer.pair(102,"{ACAD_REACTORS");
        writer.pair(330,&self.filters);
        writer.pair(102,"}");
        writer.pair(330,&self.filters);
        writer.pair(100,"AcDbFilter");
        writer.pair(100,"AcDbSpatialFilter");
        writer.pair(70,2);
        let [x,y,w,h] = self.rectangle;
        writer.point(10,[x,y]);
        writer.point(10,[x+w,y+h]);
        for (group,value) in [(210,0),(220,0),(230,1)]
        {
            writer.pair(group,value);
        }
        writer.flat_point(11,[0.0,0.0]);
        writer.pair(71,1);
        writer.pair(72,0);
        writer.pair(73,0);
        for value in [1,0,0,0,0,1,0,0,0,0,1,0].into_iter().cycle().take(24)
        {
            writer.pair(40,value);
        }
    }
}

fn dictionary(writer: &mut Writer, handle: &str, owner: &str, hard: bool, entry: Option<(&str,&str)>)
{
    writer.tag("DICTIONARY");
    writer.pair(5,handle);
    writer.pair(330,owner);
    writer.pair(100,"AcDbDictionary");
    writer.pair(280,u8::from(hard));
    writer.pair(281,1);
    if let Some((key,reference)) = entry
    {
        writer.pair(3,key);
        writer.pair(350,reference);
    }
}

/// @brief INSERT 확장 사전이 가리키는 사각형과 행렬을 실제 객체로 저장한다.
pub(super) fn objects(writer: &mut Writer, clips: &[Clip])
{
    let root = writer.handle();
    writer.section("OBJECTS");
    dictionary(writer,&root,"0",false,None);
    for clip in clips
    {
        clip.objects(writer);
    }
    writer.tag("ENDSEC");
}
