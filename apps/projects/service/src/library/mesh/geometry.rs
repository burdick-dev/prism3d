use super::xml::{Invalid, Parsed, Tag};

pub(super) type Point = [f64; 3];
pub(super) type Triangle = [Point; 3];

pub(super) fn number(raw: &str) -> Parsed<f64> {
    if raw.len() > 64 {
        return Err(Invalid);
    }
    let value: f64 = raw.parse().map_err(|_parse_error| Invalid)?;
    bounded(value)
}

fn bounded(value: f64) -> Parsed<f64> {
    (value.abs() <= 1e9).then_some(value).ok_or(Invalid)
}

fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

fn subtract([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [x - a, y - b, z - c]
}

pub(super) fn checked([a, b, c]: Triangle) -> Parsed<Triangle> {
    if cross(subtract(b, a), subtract(c, a)) == [0.; 3] {
        return Err(Invalid);
    }
    Ok([a, b, c])
}

pub(super) struct Transform([Point; 4]);

impl Transform {
    pub(super) fn read(tag: &Tag<'_>) -> Parsed<Self> {
        let Some(raw) = tag.get("transform") else {
            return Ok(Self([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.; 3]]));
        };
        let mut fields = raw.split_ascii_whitespace();
        let mut rows = [[0.; 3]; 4];
        for value in rows.iter_mut().flatten() {
            *value = number(fields.next().ok_or(Invalid)?)?;
        }
        let [a, b, c] = cross(rows[0], rows[1]);
        let [x, y, z] = rows[2];
        if fields.next().is_some() || a * x + b * y + c * z == 0. {
            return Err(Invalid);
        }
        Ok(Self(rows))
    }

    pub(super) fn apply(&self, triangle: Triangle) -> Parsed<Triangle> {
        // 3MF multiplies row vectors [x y z 1] by a 4 x 3 matrix.
        let [a, b, c, t] = self.0;
        let mut result = [[0.; 3]; 3];
        for (out, [x, y, z]) in result.iter_mut().zip(triangle) {
            for i in 0..3 {
                out[i] = bounded(x * a[i] + y * b[i] + z * c[i] + t[i])?;
            }
        }
        checked(result)
    }
}

pub(super) fn pack(build: Vec<Triangle>, millimeters: f64) -> Parsed<Vec<u8>> {
    let mut bytes = Vec::with_capacity(build.len() * 36);
    for triangle in build {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "binary STL stores float32, and the lines below refuse a collapsed or oversized result"
        )]
        let points = triangle.map(|point| point.map(|v| (v * millimeters) as f32));
        // Even a valid source triangle can collapse at float32 precision.
        checked(points.map(|point| point.map(f64::from)))?;
        for value in points.into_iter().flatten() {
            if value.abs() > 1e6 {
                return Err(Invalid);
            }
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(bytes)
}
