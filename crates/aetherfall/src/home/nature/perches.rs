use std::collections::BTreeMap;

use super::singers::{Kind, Perch, Singer};

/// Metres from the city root, east, up and south.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(transparent)]
pub struct Point(pub [f32; 3]);

impl Point {
    pub fn distance_squared(self, other: Self) -> f32 {
        let [x, y, z] = self.0;
        let [a, b, c] = other.0;
        (x - a).powi(2) + (y - b).powi(2) + (z - c).powi(2)
    }
}

pub struct Plant<'a> {
    pub species: &'a str,
    pub foot: Point,
    pub height: f32,
}

#[derive(Default)]
struct Sites {
    overhead: Option<f32>,
    points: Vec<Point>,
}

#[derive(Default)]
pub struct Perches(Vec<Sites>);

impl Perches {
    pub fn of<'a>(plants: impl IntoIterator<Item = Plant<'a>>, singers: &[Singer]) -> Self {
        let mut cells = vec![BTreeMap::new(); singers.len()];
        let mut gardens = false;
        for plant in plants {
            gardens = true;
            let [x, y, z] = plant.foot.0;
            let cell = ((x / 20.).floor() as i32, (z / 20.).floor() as i32);
            for (kind, singer) in singers.iter().enumerate() {
                if let Perch::Plants(prefixes, height) = &singer.perch
                    && prefixes
                        .iter()
                        .any(|prefix| plant.species.starts_with(prefix))
                {
                    cells[kind]
                        .entry(cell)
                        .or_insert(Point([x, y + plant.height * height, z]));
                }
            }
        }
        let sites = cells
            .into_iter()
            .zip(singers)
            .map(|(cells, singer)| {
                let mut sites = Sites::default();
                match &singer.perch {
                    Perch::Overhead(m) => sites.overhead = Some(*m),
                    Perch::Water(points) if gardens || singer.water() => {
                        sites.points.clone_from(points)
                    }
                    Perch::Water(_) => {}
                    Perch::Plants(..) => sites.points = cells.into_values().collect(),
                }
                sites.points.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
                sites
            })
            .collect();
        Self(sites)
    }

    pub fn near(
        &self,
        kind: Kind,
        listener: Point,
        reach: f32,
    ) -> impl Iterator<Item = Point> + '_ {
        let sites = &self.0[kind];
        let [x, y, z] = listener.0;
        let overhead = sites.overhead.map(|h| Point([x + h * 0.6, y + h, z]));
        let first = sites.points.partition_point(|p| p.0[0] < x - reach);
        sites.points[first..]
            .iter()
            .copied()
            .take_while(move |p| p.0[0] <= x + reach)
            .chain(overhead)
            .filter(move |p| p.distance_squared(listener) < reach * reach)
    }
}
