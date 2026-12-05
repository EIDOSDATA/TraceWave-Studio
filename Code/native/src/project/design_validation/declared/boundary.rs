//! @brief 닫힌 선분과 원호의 최근접 거리와 원본 방향의 좌표를 계산한다.

use crate::project::drawing::edges::{self, Edge, Point};

pub(super) fn add(a: Point, b: Point) -> Point
{
    [a[0] + b[0], a[1] + b[1]]
}

pub(super) fn sub(a: Point, b: Point) -> Point
{
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn mul(a: Point, factor: f64) -> Point
{
    a.map(|value| value * factor)
}

fn dot(a: Point, b: Point) -> f64
{
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: Point, b: Point) -> f64
{
    a[0] * b[1] - a[1] * b[0]
}

pub(super) fn norm([x, y]: Point) -> f64
{
    x.hypot(y)
}

fn angle([x, y]: Point) -> f64
{
    y.atan2(x)
}

#[derive(Clone, Copy)]
pub(super) enum Curve
{
    Segment(Point, Point),
    Circular(Arc),
}

#[derive(Clone, Copy)]
pub(super) struct Arc
{
    pub(super) center: Point,
    pub(super) radius: f64,
    pub(super) start: f64,
    pub(super) sweep: f64,
}

impl Arc
{
    pub(super) fn circle(center: Point, radius: f64) -> Self
    {
        Self {center, radius, start: 0.0, sweep: std::f64::consts::TAU}
    }

    pub(super) fn point(self, angle: f64) -> Point
    {
        add(self.center, [self.radius * angle.cos(), self.radius * angle.sin()])
    }

    pub(super) fn accepts(self, angle: f64) -> bool
    {
        let tau = std::f64::consts::TAU;
        self.sweep >= tau || (angle - self.start).rem_euclid(tau) <= self.sweep
    }
}

impl Curve
{
    pub(super) fn as_edge(self) -> Edge
    {
        match self
        {
            Self::Segment(start, end) => Edge::Line {start, end},
            Self::Circular(arc) => edges::arc(arc.center, arc.radius, arc.start.to_degrees(), arc.sweep.to_degrees()),
        }
    }

    pub(super) fn from_edge(edge: Edge) -> Self
    {
        match edge
        {
            Edge::Line {start,end} => Self::Segment(start,end),
            Edge::Arc {center,radius,start,sweep} => Self::Circular(Arc {center, radius,
                start: (start+sweep.min(0.0)).to_radians(), sweep: sweep.abs().to_radians()}),
        }
    }

    fn ends(self) -> [Point; 2]
    {
        match self
        {
            Self::Segment(a, b) => [a, b],
            Self::Circular(arc) => [arc.point(arc.start), arc.point(arc.start + arc.sweep)],
        }
    }

    /// @brief 축 방향 극값과 원형 외곽의 반경 극값을 끝점과 같은 순서로 내보낸다.
    pub(super) fn extrema(self, center: Option<Point>) -> impl Iterator<Item = Point>
    {
        use std::f64::consts::{FRAC_PI_2, PI};
        let [a,b] = self.ends();
        let mut points = [Some(a), Some(b), None, None, None, None, None];
        if let Self::Circular(arc) = self
        {
            let angles = [Some(0.0), Some(FRAC_PI_2), Some(PI), Some(3.0 * PI / 2.0),
                center.map(|center| angle(sub(arc.center, center)))];
            for (point, angle) in points[2..].iter_mut().zip(angles)
            {
                *point = angle.filter(|&angle| arc.accepts(angle)).map(|angle| arc.point(angle));
            }
        }
        points.into_iter().flatten()
    }

    pub(super) fn from_point(self, point: Point) -> Witness
    {
        let nearest = match self
        {
            Self::Segment(a,b) =>
            {
                let direction = sub(b,a);
                let length = dot(direction,direction);
                let factor = if length == 0.0 {0.0} else {(dot(sub(point,a),direction)/length).clamp(0.0,1.0)};
                add(a,mul(direction,factor))
            }
            Self::Circular(arc) =>
            {
                let delta = sub(point,arc.center);
                let angle = angle(delta);
                if norm(delta) > 0.0 && arc.accepts(angle)
                {
                    arc.point(angle)
                }
                else
                {
                    let [a,b] = self.ends();
                    if norm(sub(point,b)) < norm(sub(point,a)) {b} else {a}
                }
            }
        };
        Witness::new(point,nearest)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Witness
{
    pub(super) distance: f64,
    pub(super) left: Point,
    pub(super) right: Point,
}

impl Witness
{
    fn new(left: Point, right: Point) -> Self
    {
        Self {distance: norm(sub(left, right)), left, right}
    }

    pub(super) fn overlap(point: Point) -> Self
    {
        Self {distance: 0.0, left: point, right: point}
    }

    fn reverse(self) -> Self
    {
        Self {left: self.right, right: self.left, ..self}
    }

    pub(super) fn consider(&mut self, other: Self)
    {
        if other.distance < self.distance
        {
            *self = other;
        }
    }
}

/// @brief 해석형 교점과 공통 법선 후보를 유한 선분 및 원호의 범위 안에서 대조한다.
pub(super) fn separation(left: Curve, right: Curve) -> Witness
{
    let [a,b] = left.ends();
    let mut nearest = right.from_point(a);
    nearest.consider(right.from_point(b));
    for point in right.ends()
    {
        nearest.consider(left.from_point(point).reverse());
    }
    match (left,right)
    {
        (Curve::Segment(a,b),Curve::Segment(c,d)) =>
        {
            let (u,v,offset) = (sub(b,a),sub(d,c),sub(c,a));
            let denominator = cross(u,v);
            if denominator != 0.0
            {
                let (t,s) = (cross(offset,v)/denominator,cross(offset,u)/denominator);
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s)
                {
                    return Witness::overlap(add(a,mul(u,t)));
                }
            }
        }
        (Curve::Segment(a,b),Curve::Circular(arc)) => segment_arc(a,b,arc,&mut nearest),
        (Curve::Circular(arc),Curve::Segment(a,b)) => return separation(Curve::Segment(a,b),Curve::Circular(arc)).reverse(),
        (Curve::Circular(a),Curve::Circular(b)) => arcs(a,b,&mut nearest),
    }
    nearest
}

fn segment_arc(a: Point, b: Point, arc: Arc, nearest: &mut Witness)
{
    let vector = sub(b,a);
    let length_squared = dot(vector,vector);
    if length_squared <= 0.0
    {
        return;
    }
    let delta = sub(arc.center,a);
    let middle = dot(delta,vector)/length_squared;
    let perpendicular = norm(sub(delta,mul(vector,middle)));
    if perpendicular <= arc.radius
    {
        let half = ((arc.radius-perpendicular)*(arc.radius+perpendicular)/length_squared).sqrt();
        for t in [middle-half,middle+half]
        {
            let point = add(a,mul(vector,t));
            if (0.0..=1.0).contains(&t) && arc.accepts(angle(sub(point,arc.center)))
            {
                nearest.consider(Witness::overlap(point));
            }
        }
    }
    let length = length_squared.sqrt();
    let normal = [-vector[1]/length,vector[0]/length];
    for sign in [-1.0,1.0]
    {
        let direction = mul(normal,sign);
        if arc.accepts(angle(direction))
        {
            let point = add(arc.center,mul(direction,arc.radius));
            nearest.consider(Curve::Segment(a,b).from_point(point).reverse());
        }
    }
}

fn arcs(a: Arc, b: Arc, nearest: &mut Witness)
{
    let delta = sub(b.center,a.center);
    let distance = norm(delta);
    if distance == 0.0
    {
        for angle in [a.start,a.start+a.sweep,b.start,b.start+b.sweep]
        {
            if a.accepts(angle) && b.accepts(angle)
            {
                nearest.consider(Witness {distance: (a.radius-b.radius).abs(), left: a.point(angle), right: b.point(angle)});
            }
        }
        return;
    }
    let direction = mul(delta,1.0/distance);
    for sign_a in [-1.0,1.0]
    {
        for sign_b in [-1.0,1.0]
        {
            let angle_a = angle(mul(direction,sign_a));
            let angle_b = angle(mul(direction,sign_b));
            if a.accepts(angle_a) && b.accepts(angle_b)
            {
                nearest.consider(Witness::new(a.point(angle_a),b.point(angle_b)));
            }
        }
    }
    if (a.radius-b.radius).abs() <= distance && distance <= a.radius+b.radius
    {
        let along = (distance.powi(2)+(a.radius-b.radius)*(a.radius+b.radius))/(2.0*distance);
        let height = ((a.radius-along)*(a.radius+along)).max(0.0).sqrt();
        let midpoint = add(a.center,mul(direction,along));
        for sign in [-1.0,1.0]
        {
            let point = add(midpoint,[-direction[1]*height*sign,direction[0]*height*sign]);
            if a.accepts(angle(sub(point,a.center))) && b.accepts(angle(sub(point,b.center)))
            {
                nearest.consider(Witness::overlap(point));
            }
        }
    }
}
