//! @brief 투영한 동박 시트의 면과 Yee 전기장 변의 연결 성분을 대조한다.

use super::{Electrode, Port, Value, uuid};
use super::super::validate_mesh;
use crate::{Error, Result};
use std::collections::BTreeMap;
use uuid::Uuid;

const CONTACT_MM: f64 = 1e-7;

struct Components
{
    parents: Vec<usize>,
}

impl Components
{
    fn new(count: usize) -> Self
    {
        Self {parents:(0..count).collect()}
    }

    fn root(&mut self, mut node: usize) -> usize
    {
        while self.parents[node] != node
        {
            self.parents[node] = self.parents[self.parents[node]];
            node = self.parents[node];
        }
        node
    }

    fn join(&mut self, left: usize, right: usize)
    {
        let left = self.root(left);
        let right = self.root(right);
        self.parents[right] = left;
    }
}

/** @brief 각 도체가 실제 격자에서 연결되고 계획한 성분과 단자 접촉을 유지하는지 확인한다. */
pub(super) fn check<'a>(mesh: &[Vec<f64>; 3], electrodes: &BTreeMap<Uuid, Electrode>,
    ports: impl IntoIterator<Item = (&'a Value, &'a Port)>) -> Result<()>
{
    validate_mesh(mesh)?;
    let [nx, ny, nz] = mesh.each_ref().map(Vec::len);
    let layers = electrodes.values().map(|electrode| line_index(&mesh[2], electrode.z_mm)).collect::<Result<Vec<_>>>()?;
    let shapes: Vec<_> = electrodes.values().collect();
    let node = |[x, y, z]: [usize; 3]| (z * ny + y) * nx + x;
    let mut graph = Components::new(nx * ny * nz);
    let mut shape_graph = Components::new(shapes.len());
    let mut visited = vec![usize::MAX; nx * ny * nz];
    let mut memberships = Vec::with_capacity(shapes.len());
    for (index, (shape, &z)) in shapes.iter().zip(&layers).enumerate()
    {
        let mut members = Vec::new();
        for contour in &shape.contours
        {
            contour.visit_yee_edges(mesh, |[x1,y1], [x2,y2]| {
                let left = node([x1,y1,z]);
                let right = node([x2,y2,z]);
                graph.join(left, right);
                for endpoint in [left, right]
                {
                    if visited[endpoint] != index
                    {
                        visited[endpoint] = index;
                        members.push(endpoint);
                    }
                }
            });
        }
        for (other_index, other) in shapes[..index].iter().enumerate()
        {
            if layers[other_index] == z && shape.net == other.net && shape.sheet == other.sheet
                && shape.contours.iter().any(|contour| other.contours.iter().any(|other| contour.within_gap(other, CONTACT_MM)))
            {
                shape_graph.join(index, other_index);
            }
        }
        members.sort_unstable();
        memberships.push(members);
    }
    check_components(&memberships, &mut graph, &mut shape_graph)?;
    let electrode_rows: BTreeMap<_, _> = electrodes.keys().copied().zip(&memberships).collect();
    for (source, port) in ports
    {
        let start = point_index(mesh, port.start_mm)?;
        let stop = point_index(mesh, port.stop_mm)?;
        if start[2].abs_diff(stop[2]) < 2
        {
            return Err(Error::Connectivity("수직 급전 간극에 두 개 이상의 Yee 격자가 필요합니다."));
        }
        for (id, point) in [(uuid(&source["reference_geometry_id"])?, start), (uuid(&source["positive_geometry_id"])?, stop)]
        {
            if electrode_rows.get(&id).is_none_or(|members| members.binary_search(&node(point)).is_err())
            {
                return Err(Error::Connectivity("급전 단자가 지정한 도체의 실제 Yee 전기장 변에 이어져야 합니다."));
            }
        }
    }
    Ok(())
}

fn check_components(memberships: &[Vec<usize>], graph: &mut Components, shapes: &mut Components) -> Result<()>
{
    let mut expected_to_grid = BTreeMap::new();
    let mut grid_to_expected = BTreeMap::new();
    for (index, members) in memberships.iter().enumerate()
    {
        let Some(&first) = members.first() else
        {
            return Err(Error::Connectivity("실제 Yee 격자에서 점유하는 전기장 변이 없는 시트가 있습니다."));
        };
        let root = graph.root(first);
        if members.iter().any(|&member| graph.root(member) != root)
        {
            return Err(Error::Connectivity("동박 시트 하나가 Yee 격자에서 여러 연결 성분으로 끊어졌습니다."));
        }
        let expected = shapes.root(index);
        if expected_to_grid.insert(expected, root).is_some_and(|old| old != root)
            || grid_to_expected.insert(root, expected).is_some_and(|old| old != expected)
        {
            return Err(Error::Connectivity("Yee 격자가 계획한 동박 연결 성분을 추가로 잇거나 끊습니다."));
        }
    }
    Ok(())
}

fn line_index(axis: &[f64], value: f64) -> Result<usize>
{
    axis.iter().position(|line| (*line - value).abs() <= 1e-9)
        .ok_or(Error::Connectivity("동박 시트와 급전 단자가 지정한 격자선에 있어야 합니다."))
}

fn point_index(mesh: &[Vec<f64>; 3], [x,y,z]: [f64; 3]) -> Result<[usize; 3]>
{
    Ok([line_index(&mesh[0], x)?, line_index(&mesh[1], y)?, line_index(&mesh[2], z)?])
}
