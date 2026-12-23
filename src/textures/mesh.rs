//! Triangle meshes used for the guitar fret and hammer-on cap.
use super::types::Vertex;
use crate::library::path;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

#[derive(Default, Copy, Clone)]
struct Corner {
    position: usize,
    uv: Option<usize>,
    normal: Option<usize>,
}

fn index(field: &str) -> Option<usize> {
    field.parse::<usize>().ok()?.checked_sub(1)
}

fn corner(token: &str) -> Option<Corner> {
    let mut fields = token.split('/');
    let position = index(fields.next()?)?;
    let mut optional = || match fields.next() {
        Some("") | None => Some(None),
        Some(field) => index(field).map(Some),
    };
    Some(Corner {
        position,
        uv: optional()?,
        normal: optional()?,
    })
}

fn components<const N: usize>(fields: &mut std::str::SplitAsciiWhitespace<'_>) -> Option<[f32; N]> {
    let mut result = [0.; N];
    for component in &mut result {
        *component = fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?;
    }
    Some(result)
}

pub(crate) fn load_obj(filename: &[u8], scale: f32, out: &mut Vec<Vertex>) -> io::Result<()> {
    let file = path(filename)?;
    if !file.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Couldn't open object file {}", file.display()),
        ));
    }
    parse(BufReader::new(File::open(&file)?), &file, scale, out)
}

fn parse(
    mut input: impl BufRead,
    file: &Path,
    scale: f32,
    out: &mut Vec<Vertex>,
) -> io::Result<()> {
    let error = |msg: &str, line: usize| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{msg} in {}:{line}", file.display()),
        )
    };
    let mut positions = vec![];
    let mut normals = vec![];
    let mut uvs = vec![];
    let mut faces = vec![];
    let mut row = Vec::new();
    let mut line = 0;
    loop {
        row.clear();
        if input.read_until(b'\n', &mut row)? == 0 {
            break;
        }
        line += 1;
        let Some(prefix) = row.get(..2) else {
            continue;
        };
        if !matches!(prefix, b"v " | b"vt" | b"vn" | b"f ") {
            continue;
        }
        let text = std::str::from_utf8(&row).map_err(|_| error("Invalid geometry", line))?;
        let mut fields = text.split_ascii_whitespace();
        fields.next();
        match prefix {
            b"v " => {
                let point =
                    components::<3>(&mut fields).ok_or_else(|| error("Invalid vertex", line))?;
                let scaled = point.map(|x| x * scale);
                if !scaled.iter().all(|v| v.is_finite()) {
                    return Err(error("Invalid vertex", line));
                }
                positions.push(scaled);
            }
            b"vt" => uvs.push(
                components::<2>(&mut fields)
                    .ok_or_else(|| error("Invalid texture coordinate", line))?,
            ),
            b"vn" => {
                let n =
                    components::<3>(&mut fields).ok_or_else(|| error("Invalid normal", line))?;
                // Keep the original sum-of-magnitudes normalization.
                let sum = n[0].abs() + n[1].abs() + n[2].abs();
                if sum == 0. || !sum.is_finite() {
                    return Err(error("Invalid normal", line));
                }
                normals.push(n.map(|v| v / sum));
            }
            _ => {
                let mut face = [Corner::default(); 3];
                for point in &mut face {
                    let token = fields
                        .next()
                        .ok_or_else(|| error("Only triangle faces allowed", line))?;
                    *point = corner(token).ok_or_else(|| error("Invalid face", line))?;
                }
                if fields.next().is_some() {
                    return Err(error("Only triangle faces allowed", line));
                }
                if face.iter().any(|c| {
                    c.uv.is_some() != face[0].uv.is_some()
                        || c.normal.is_some() != face[0].normal.is_some()
                }) {
                    return Err(error("Invalid face", line));
                }
                faces.push((line, face));
            }
        }
    }

    // Resolve only after parsing so forward references work. Validate the
    // complete mesh before appending any of its vertices to a live object.
    for &(number, face) in &faces {
        if face.iter().any(|p| {
            p.position >= positions.len()
                || p.normal.is_some_and(|i| i >= normals.len())
                || p.uv.is_some_and(|i| i >= uvs.len())
        }) {
            return Err(error("Invalid face", number));
        }
    }
    let count = faces
        .len()
        .checked_mul(3)
        .filter(|n| *n <= (i32::MAX as usize).saturating_sub(out.len()))
        .ok_or_else(|| error("Too many faces", line))?;
    out.try_reserve(count).map_err(io::Error::other)?;
    for (_, face) in faces {
        for p in face {
            out.push(Vertex {
                position: positions[p.position],
                uv: p.uv.map_or([0.; 2], |i| uvs[i]),
                normal: p.normal.map_or([0.; 3], |i| normals[i]),
                color: [1.; 4],
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indices_are_one_based_forward_references_and_normals_use_component_sum() {
        let mut vertices = Vec::new();
        let data = b"f 1//1 2//1 3//1\nv 1.5 0 0\nv 0 1 0\nv 0 0 1\nvn -1 1 2\n";
        parse(data.as_slice(), Path::new("cap"), 2., &mut vertices).unwrap();
        assert_eq!(vertices[0].position, [3., 0., 0.]);
        assert_eq!(vertices[1].normal, [-0.25, 0.25, 0.5]);
        assert_eq!(vertices[2].uv, [0., 0.]);
        for bad in [
            "f 1 2 4",
            "f 1/1 2/1 3/1",
            "f 1//2 2//2 3//2",
            "f 1 0 3",
            "f 1 2",
            "f 1 2 3 4",
            "f 1 2//1 3",
            "vn 0 0 0",
            "v 1 2 NaN",
        ] {
            let input = [data.as_slice(), bad.as_bytes()].concat();
            let err = parse(input.as_slice(), Path::new("cap"), 1., &mut vertices).unwrap_err();
            assert!(err.to_string().ends_with("cap:6"));
            assert_eq!(vertices.len(), 3);
        }
    }

    #[test]
    fn all_bundled_frets_parse_in_triangle_order() {
        for theme in ["default", "performous+ (Black)", "performous+ (Colors)"] {
            for (name, count) in [("fret", 176), ("fret_tap", 40)] {
                let mut vertices = Vec::new();
                let path = format!("data/themes/{theme}/{name}.obj");
                load_obj(path.as_bytes(), 1., &mut vertices).unwrap();
                assert_eq!(vertices.len(), count * 3);
            }
        }
    }
}
