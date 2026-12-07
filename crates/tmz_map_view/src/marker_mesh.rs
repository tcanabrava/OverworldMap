//! A gabled roof gives the home token the familiar board-game house silhouette.
use bevy::prelude::*;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};
pub fn house_roof() -> Mesh {
    let vertices = [
        Vec3::new(-13., -12., 0.),
        Vec3::new(13., -12., 0.),
        Vec3::new(0., -12., 11.),
        Vec3::new(-13., 12., 0.),
        Vec3::new(13., 12., 0.),
        Vec3::new(0., 12., 11.),
    ];
    let faces: &[&[usize]] = &[
        &[0, 1, 2],
        &[3, 5, 4],
        &[0, 2, 5, 3],
        &[1, 4, 5, 2],
        &[0, 3, 4, 1],
    ];
    let mut positions = vec![];
    let mut normals = vec![];
    for face in faces {
        let n = (vertices[face[1]] - vertices[face[0]])
            .cross(vertices[face[2]] - vertices[face[0]])
            .normalize();
        for i in 1..face.len() - 1 {
            for index in [face[0], face[i], face[i + 1]] {
                positions.push(vertices[index].to_array());
                normals.push(n.to_array());
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh
}

pub fn diamond() -> Mesh {
    let rim = [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::NEG_Y];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for index in 0..4 {
        let a = rim[index];
        let b = rim[(index + 1) % 4];
        for [a, b, c] in [[a, b, Vec3::Z], [b, a, Vec3::NEG_Z]] {
            let normal = (b - a).cross(c - a).normalize().to_array();
            positions.extend([a.to_array(), b.to_array(), c.to_array()]);
            normals.extend([normal; 3]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh
}
