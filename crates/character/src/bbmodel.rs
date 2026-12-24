//! Loader for Blockbench `.bbmodel` files ("Generic model" / free format).
//!
//! Supported: groups (bones) with pivots and rest rotations, mesh elements
//! (quads/triangles with per-vertex UVs), cube elements (per-face UV
//! rectangles, inflate; face UV rotation is not supported yet), one
//! embedded PNG texture and bone rotation animations (linear, smooth /
//! Catmull-Rom and step keyframes). Position/scale channels and Molang
//! expressions are reported as errors instead of being silently dropped.

use std::collections::HashMap;
use std::fmt;

use serde_json::Value;

use crate::animation::{Animation, Interpolation, Keyframe, Track};
use crate::math::{self, Mat3, Vec3};
use crate::model::{Bone, BoneMesh, CharacterModel, ModelTexture};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError(pub String);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bbmodel: {}", self.0)
    }
}

impl std::error::Error for LoadError {}

fn err<T>(message: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError(message.into()))
}

fn number(value: &Value) -> Result<f32, LoadError> {
    match value {
        Value::Number(n) => Ok(n.as_f64().unwrap_or(0.0) as f32),
        Value::String(s) if s.trim().is_empty() => Ok(0.0),
        Value::String(s) => {
            s.trim().parse::<f32>().or_else(|_| err(format!("unsupported expression {s:?} (only numbers)")))
        }
        Value::Null => Ok(0.0),
        other => err(format!("expected a number, found {other}")),
    }
}

fn vec3(value: Option<&Value>) -> Result<Vec3, LoadError> {
    match value {
        None | Some(Value::Null) => Ok([0.0; 3]),
        Some(Value::Array(items)) if items.len() == 3 => {
            Ok([number(&items[0])?, number(&items[1])?, number(&items[2])?])
        }
        Some(other) => err(format!("expected [x, y, z], found {other}")),
    }
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Parses a `.bbmodel` file.
pub fn load_bbmodel(json: &str) -> Result<CharacterModel, LoadError> {
    let root: Value = serde_json::from_str(json).map_err(|e| LoadError(format!("invalid JSON: {e}")))?;
    let resolution = root.get("resolution");
    let res_w = resolution.and_then(|r| r.get("width")).map(number).transpose()?.unwrap_or(16.0);
    let res_h = resolution.and_then(|r| r.get("height")).map(number).transpose()?.unwrap_or(16.0);

    let texture_json = root.get("textures").and_then(Value::as_array).and_then(|t| t.first());
    let uv_size = [
        texture_json.and_then(|t| t.get("uv_width")).map(number).transpose()?.unwrap_or(res_w),
        texture_json.and_then(|t| t.get("uv_height")).map(number).transpose()?.unwrap_or(res_h),
    ];
    let texture = texture_json.map(parse_texture).transpose()?;

    let elements: HashMap<&str, &Value> = root
        .get("elements")
        .and_then(Value::as_array)
        .map(|list| list.iter().map(|e| (str_field(e, "uuid"), e)).collect())
        .unwrap_or_default();

    // Bones, parents first. Elements outside any group go to a synthetic root.
    let mut bones: Vec<Bone> = Vec::new();
    let mut bone_of_uuid: HashMap<String, usize> = HashMap::new();
    let mut bounds = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    let outliner = root.get("outliner").and_then(Value::as_array).cloned().unwrap_or_default();
    let loose: Vec<&Value> = outliner.iter().filter(|n| n.is_string()).collect();
    if !loose.is_empty() {
        bones.push(Bone {
            name: "root".into(),
            parent: None,
            pivot: [0.0; 3],
            rest_rotation: [0.0; 3],
            mesh: BoneMesh::default(),
        });
        for node in loose {
            add_element(&mut bones[0], &elements, node, uv_size, &mut bounds)?;
        }
    }
    for node in outliner.iter().filter(|n| n.is_object()) {
        add_group(node, None, &mut bones, &mut bone_of_uuid, &elements, uv_size, &mut bounds)?;
    }
    if bones.is_empty() {
        return err("the model has no geometry");
    }

    let mut animations = Vec::new();
    for anim in root.get("animations").and_then(Value::as_array).into_iter().flatten() {
        animations.push(parse_animation(anim, &bones, &bone_of_uuid)?);
    }

    let (bounds_min, bounds_max) = if bounds.0[0].is_finite() { bounds } else { ([0.0; 3], [0.0; 3]) };
    Ok(CharacterModel { bones, animations, texture, bounds_min, bounds_max })
}

fn add_group(
    node: &Value,
    parent: Option<usize>,
    bones: &mut Vec<Bone>,
    bone_of_uuid: &mut HashMap<String, usize>,
    elements: &HashMap<&str, &Value>,
    uv_size: [f32; 2],
    bounds: &mut (Vec3, Vec3),
) -> Result<(), LoadError> {
    let index = bones.len();
    bones.push(Bone {
        name: str_field(node, "name").to_owned(),
        parent,
        pivot: vec3(node.get("origin"))?,
        rest_rotation: vec3(node.get("rotation"))?,
        mesh: BoneMesh::default(),
    });
    bone_of_uuid.insert(str_field(node, "uuid").to_owned(), index);
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        if child.is_string() {
            add_element(&mut bones[index], elements, child, uv_size, bounds)?;
        } else {
            add_group(child, Some(index), bones, bone_of_uuid, elements, uv_size, bounds)?;
        }
    }
    Ok(())
}

fn add_element(
    bone: &mut Bone,
    elements: &HashMap<&str, &Value>,
    uuid: &Value,
    uv_size: [f32; 2],
    bounds: &mut (Vec3, Vec3),
) -> Result<(), LoadError> {
    let uuid = uuid.as_str().unwrap_or("");
    let Some(element) = elements.get(uuid) else {
        return err(format!("outliner references unknown element {uuid}"));
    };
    if element.get("visibility") == Some(&Value::Bool(false))
        || element.get("export") == Some(&Value::Bool(false))
    {
        return Ok(());
    }
    let origin = vec3(element.get("origin"))?;
    let rotation = Mat3::from_euler_zyx_degrees(vec3(element.get("rotation"))?);
    let faces: Vec<Face> = match str_field(element, "type") {
        "mesh" => mesh_faces(element)?,
        "cube" | "" => cube_faces(element, origin)?,
        other => return err(format!("unsupported element type {other:?}")),
    };
    let mesh = &mut bone.mesh;
    for face in faces {
        // Model space: element origin + rotated vertex; then relative to the bone pivot.
        let corners: Vec<Vec3> = face.corners.iter().map(|&p| math::add(origin, rotation.apply(p))).collect();
        for p in &corners {
            for axis in 0..3 {
                bounds.0[axis] = bounds.0[axis].min(p[axis]);
                bounds.1[axis] = bounds.1[axis].max(p[axis]);
            }
        }
        let normal = math::normalize(rotation.apply(face.normal));
        let base = mesh.positions.len() as u32;
        for (p, uv) in corners.iter().zip(&face.uvs) {
            mesh.positions.push(math::sub(*p, bone.pivot));
            mesh.normals.push(normal);
            mesh.uvs.push([uv[0] / uv_size[0], uv[1] / uv_size[1]]);
        }
        for i in 1..corners.len() as u32 - 1 {
            mesh.indices.extend_from_slice(&[base, base + i, base + i + 1]);
        }
    }
    Ok(())
}

/// A convex polygon in element-local space, corners counter-clockwise seen
/// from outside, with its outward normal and UVs in texture units.
struct Face {
    corners: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    normal: Vec3,
}

fn mesh_faces(element: &Value) -> Result<Vec<Face>, LoadError> {
    let Some(vertices) = element.get("vertices").and_then(Value::as_object) else {
        return err("mesh element without vertices");
    };
    let mut points: HashMap<&str, Vec3> = HashMap::new();
    for (key, value) in vertices {
        points.insert(key, vec3(Some(value))?);
    }
    let centre = {
        let sum = points.values().fold([0.0; 3], |a, p| math::add(a, *p));
        math::scale(sum, 1.0 / points.len().max(1) as f32)
    };
    let mut faces = Vec::new();
    for face in element.get("faces").and_then(Value::as_object).into_iter().flat_map(|f| f.values()) {
        let keys: Vec<&str> = face
            .get("vertices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if keys.len() < 3 {
            continue;
        }
        let mut corners = Vec::with_capacity(keys.len());
        let mut uvs = Vec::with_capacity(keys.len());
        for key in &keys {
            let Some(p) = points.get(key) else {
                return err(format!("face references unknown vertex {key}"));
            };
            corners.push(*p);
            let uv = face.get("uv").and_then(|uv| uv.get(*key));
            uvs.push(match uv.and_then(Value::as_array) {
                Some(uv) if uv.len() == 2 => [number(&uv[0])?, number(&uv[1])?],
                _ => [0.0, 0.0],
            });
        }
        faces.push(order_polygon(corners, uvs, centre));
    }
    Ok(faces)
}

/// Sorts a convex polygon's corners counter-clockwise around its outward
/// normal (Blockbench does not guarantee an order for quad vertices).
fn order_polygon(corners: Vec<Vec3>, uvs: Vec<[f32; 2]>, element_centre: Vec3) -> Face {
    let n = corners.len() as f32;
    let centre = math::scale(corners.iter().fold([0.0; 3], |a, p| math::add(a, *p)), 1.0 / n);
    // Newell's method gives the normal for any vertex order up to sign...
    let mut normal = [0.0; 3];
    let mut best = 0.0;
    for i in 0..corners.len() {
        for j in i + 1..corners.len() {
            let c = math::cross(math::sub(corners[i], centre), math::sub(corners[j], centre));
            let len = math::dot(c, c);
            if len > best {
                best = len;
                normal = c;
            }
        }
    }
    // ...and pointing away from the element centre fixes the sign.
    if math::dot(normal, math::sub(centre, element_centre)) < 0.0 {
        normal = math::scale(normal, -1.0);
    }
    let normal = math::normalize(normal);
    let axis_u = math::normalize(math::sub(corners[0], centre));
    let axis_v = math::cross(normal, axis_u);
    let mut order: Vec<(f32, usize)> = corners
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = math::sub(*p, centre);
            (math::dot(d, axis_v).atan2(math::dot(d, axis_u)), i)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    Face {
        corners: order.iter().map(|&(_, i)| corners[i]).collect(),
        uvs: order.iter().map(|&(_, i)| uvs[i]).collect(),
        normal,
    }
}

fn cube_faces(element: &Value, origin: Vec3) -> Result<Vec<Face>, LoadError> {
    let inflate = element.get("inflate").map(number).transpose()?.unwrap_or(0.0);
    let from = vec3(element.get("from"))?.map(|v| v - inflate);
    let to = vec3(element.get("to"))?.map(|v| v + inflate);
    // Corners relative to the element origin (the rotation pivot).
    let (a, b) = (math::sub(from, origin), math::sub(to, origin));
    let [x0, y0, z0] = a;
    let [x1, y1, z1] = b;
    // Corners: top-left, top-right, bottom-right, bottom-left seen from outside.
    let sides: [(&str, [Vec3; 4], Vec3); 6] = [
        ("north", [[x1, y1, z0], [x0, y1, z0], [x0, y0, z0], [x1, y0, z0]], [0.0, 0.0, -1.0]),
        ("south", [[x0, y1, z1], [x1, y1, z1], [x1, y0, z1], [x0, y0, z1]], [0.0, 0.0, 1.0]),
        ("east", [[x1, y1, z1], [x1, y1, z0], [x1, y0, z0], [x1, y0, z1]], [1.0, 0.0, 0.0]),
        ("west", [[x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [x0, y0, z0]], [-1.0, 0.0, 0.0]),
        ("up", [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]], [0.0, 1.0, 0.0]),
        ("down", [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]], [0.0, -1.0, 0.0]),
    ];
    let mut faces = Vec::new();
    for (name, corners, normal) in sides {
        let Some(face) = element.get("faces").and_then(|f| f.get(name)) else {
            continue;
        };
        if face.get("texture").is_some_and(Value::is_null) {
            continue; // Face explicitly without texture: not rendered by Blockbench either.
        }
        let uv = match face.get("uv").and_then(Value::as_array) {
            Some(uv) if uv.len() == 4 => [number(&uv[0])?, number(&uv[1])?, number(&uv[2])?, number(&uv[3])?],
            _ => [0.0; 4],
        };
        let [u0, v0, u1, v1] = uv;
        // Top-left etc. → counter-clockwise from outside is TL, BL, BR, TR.
        faces.push(Face {
            corners: vec![corners[0], corners[3], corners[2], corners[1]],
            uvs: vec![[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
            normal,
        });
    }
    Ok(faces)
}

fn parse_texture(texture: &Value) -> Result<ModelTexture, LoadError> {
    let source = str_field(texture, "source");
    let Some(data) = source.strip_prefix("data:image/png;base64,") else {
        return err("only embedded PNG textures are supported");
    };
    let png = decode_base64(data)?;
    let width = texture.get("width").map(number).transpose()?.unwrap_or(0.0) as u32;
    let height = texture.get("height").map(number).transpose()?.unwrap_or(0.0) as u32;
    Ok(ModelTexture { png, width, height })
}

/// Standard base64 (RFC 4648) decoder; whitespace is ignored.
pub fn decode_base64(text: &str) -> Result<Vec<u8>, LoadError> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for &c in text.as_bytes() {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let Some(v) = value(c) else {
            return err(format!("invalid base64 character {:?}", c as char));
        };
        buffer = (buffer << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn parse_animation(
    anim: &Value,
    bones: &[Bone],
    bone_of_uuid: &HashMap<String, usize>,
) -> Result<Animation, LoadError> {
    let name = str_field(anim, "name").to_owned();
    let mut rotations: Vec<Option<Track>> = vec![None; bones.len()];
    for (uuid, animator) in anim.get("animators").and_then(Value::as_object).into_iter().flatten() {
        let Some(&bone) = bone_of_uuid.get(uuid) else {
            continue; // Animators of effects or deleted bones.
        };
        let mut keyframes = Vec::new();
        for key in animator.get("keyframes").and_then(Value::as_array).into_iter().flatten() {
            let channel = str_field(key, "channel");
            let Some(point) = key.get("data_points").and_then(Value::as_array).and_then(|p| p.first()) else {
                continue;
            };
            let value = [number(&point["x"])?, number(&point["y"])?, number(&point["z"])?];
            match channel {
                "rotation" => {}
                "position" | "scale" if value == [0.0; 3] || (channel == "scale" && value == [1.0; 3]) => {
                    continue;
                }
                other => return err(format!("animation {name:?}: channel {other:?} is not supported yet")),
            }
            let interpolation = match str_field(key, "interpolation") {
                "catmullrom" => Interpolation::CatmullRom,
                "step" => Interpolation::Step,
                _ => Interpolation::Linear,
            };
            keyframes.push(Keyframe { time: number(&key["time"])?, value, interpolation });
        }
        if !keyframes.is_empty() {
            rotations[bone] = Some(Track::new(keyframes));
        }
    }
    Ok(Animation {
        length: anim.get("length").map(number).transpose()?.unwrap_or(0.0),
        looping: str_field(anim, "loop") == "loop",
        name,
        rotations,
    })
}
