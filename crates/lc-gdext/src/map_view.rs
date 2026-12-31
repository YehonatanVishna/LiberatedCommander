// SPDX-License-Identifier: GPL-3.0-or-later
//! Terrain mesh builder, water mesh builder, and shared height sampling for `MapView`.

use std::fmt;

use godot::builtin::{PackedInt32Array, PackedVector2Array, PackedVector3Array, Variant};
use godot::classes::mesh::ArrayType;
use godot::classes::mesh::PrimitiveType;
use godot::classes::{ArrayMesh, Geometry2D, INode3D, Mesh, MeshInstance3D, Node3D};
use godot::obj::EngineEnum;
use godot::obj::NewGd;
use godot::obj::Singleton;
use godot::obj::WithBaseField;
use godot::prelude::*;
use lc_data::MapData;

use crate::camera_rig::{CameraMapData, parse_plain_decimal_f64};
use crate::data_catalog::DataCatalog;

pub const TERRAIN_CHUNK_CELLS: u32 = 32;
pub const TERRAIN_NORMAL_Y: f64 = 32.0;
pub const TERRAIN_UV_WORLD_UNITS: f64 = 40.0;
pub const MAX_WATER_POLYGONS: usize = 256;
pub const MAX_WATER_POLYGON_POINTS: usize = 4_096;
pub const MAX_WATER_COORD_ABS: i64 = 1_000_000_000;
pub const MAX_WATER_SURFACE_Z_ABS: f64 = 1_000_000.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapViewError {
    InvalidMap,
    MissingDatabase,
    MissingMap,
}

impl fmt::Display for MapViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidMap => "invalid map data for terrain view",
            Self::MissingDatabase => "data catalog has no loaded database",
            Self::MissingMap => "map not found",
        };
        f.write_str(message)
    }
}

impl std::error::Error for MapViewError {}

#[derive(Clone, Debug, PartialEq)]
pub struct WaterPolygonView {
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub surface_z: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMap {
    grid: CameraMapData,
    water_polygons: Vec<WaterPolygonView>,
}

impl TerrainMap {
    pub fn from_map(map: &MapData) -> Result<Self, MapViewError> {
        let grid = CameraMapData::from_map(map).map_err(|_| MapViewError::InvalidMap)?;
        if map.water_polygons.len() > MAX_WATER_POLYGONS {
            return Err(MapViewError::InvalidMap);
        }
        let mut water_polygons = Vec::new();
        for polygon in &map.water_polygons {
            if polygon.points.len() < 3 || polygon.points.len() > MAX_WATER_POLYGON_POINTS {
                return Err(MapViewError::InvalidMap);
            }
            for point in &polygon.points {
                for coordinate in point {
                    if i128::from(*coordinate).abs() > i128::from(MAX_WATER_COORD_ABS) {
                        return Err(MapViewError::InvalidMap);
                    }
                }
            }
            let surface_z = parse_plain_decimal_f64(&polygon.surface_z)
                .map_err(|_| MapViewError::InvalidMap)?;
            if surface_z.abs() > MAX_WATER_SURFACE_Z_ABS {
                return Err(MapViewError::InvalidMap);
            }
            let points = polygon
                .points
                .iter()
                .map(|point| [point[0] as f64, point[1] as f64])
                .collect();
            water_polygons.push(WaterPolygonView {
                name: polygon.name.clone(),
                points,
                surface_z,
            });
        }
        Ok(Self {
            grid,
            water_polygons,
        })
    }

    pub fn width(&self) -> u32 {
        self.grid.width
    }

    pub fn height(&self) -> u32 {
        self.grid.height
    }

    pub fn border(&self) -> u32 {
        self.grid.border
    }

    pub fn playable_width(&self) -> u32 {
        self.grid.playable_width
    }

    pub fn playable_height(&self) -> u32 {
        self.grid.playable_height
    }

    pub fn bounds_width_world(&self) -> f64 {
        self.grid.bounds_width_world()
    }

    pub fn bounds_height_world(&self) -> f64 {
        self.grid.bounds_height_world()
    }

    pub fn height_at_world(&self, x: f64, y: f64) -> f64 {
        self.grid.height_at_world(x, y)
    }

    pub fn water_polygons(&self) -> &[WaterPolygonView] {
        &self.water_polygons
    }

    pub fn build_mesh_data(&self) -> TerrainMeshData {
        let width = self.grid.width;
        let height = self.grid.height;
        let border = self.grid.border;
        let heights = &self.grid.heights;

        let cells_x = if width == 0 { 0 } else { width - 1 };
        let cells_y = if height == 0 { 0 } else { height - 1 };
        let chunks_x = if cells_x == 0 {
            0
        } else {
            cells_x.div_ceil(TERRAIN_CHUNK_CELLS)
        };
        let chunks_y = if cells_y == 0 {
            0
        } else {
            cells_y.div_ceil(TERRAIN_CHUNK_CELLS)
        };

        let mut chunks = Vec::new();
        let mut total_vertex_count = 0usize;
        let mut total_triangle_count = 0usize;

        for cy in 0..chunks_y {
            for cx in 0..chunks_x {
                let start_gx = cx * TERRAIN_CHUNK_CELLS;
                let start_gy = cy * TERRAIN_CHUNK_CELLS;
                let cells_in_chunk_x = TERRAIN_CHUNK_CELLS.min(cells_x - start_gx);
                let cells_in_chunk_y = TERRAIN_CHUNK_CELLS.min(cells_y - start_gy);
                let vertex_width = cells_in_chunk_x + 1;
                let vertex_height = cells_in_chunk_y + 1;
                let vertex_count = (vertex_width * vertex_height) as usize;

                let mut positions = vec![[0.0_f64; 3]; vertex_count];
                let mut normals = vec![[0.0_f64; 3]; vertex_count];
                let mut uvs = vec![[0.0_f64; 2]; vertex_count];

                let width_usize = width as usize;
                for ly in 0..vertex_height {
                    for lx in 0..vertex_width {
                        let idx = (ly * vertex_width + lx) as usize;
                        let gx = start_gx + lx;
                        let gy = start_gy + ly;
                        let world_x = (f64::from(gx) - f64::from(border)) * 10.0;
                        let world_z = -(f64::from(gy) - f64::from(border)) * 10.0;
                        let height_world =
                            f64::from(heights[gy as usize * width_usize + gx as usize]) * 0.625;
                        positions[idx] = [world_x, height_world, world_z];

                        let gx_left = gx.saturating_sub(1);
                        let gx_right = (gx + 1).min(width - 1);
                        let gy_down = gy.saturating_sub(1);
                        let gy_up = (gy + 1).min(height - 1);

                        let h_left = heights[gy as usize * width_usize + gx_left as usize];
                        let h_right = heights[gy as usize * width_usize + gx_right as usize];
                        let h_down = heights[gy_down as usize * width_usize + gx as usize];
                        let h_up = heights[gy_up as usize * width_usize + gx as usize];

                        let nx = f64::from(h_left) - f64::from(h_right);
                        let ny = TERRAIN_NORMAL_Y;
                        let nz = f64::from(h_up) - f64::from(h_down);
                        let len = (nx * nx + ny * ny + nz * nz).sqrt();
                        normals[idx] = [nx / len, ny / len, nz / len];
                        uvs[idx] = [
                            world_x / TERRAIN_UV_WORLD_UNITS,
                            (-world_z) / TERRAIN_UV_WORLD_UNITS,
                        ];
                    }
                }

                let mut indices = Vec::new();
                for ly in 0..cells_in_chunk_y {
                    for lx in 0..cells_in_chunk_x {
                        let i0 = ly * vertex_width + lx;
                        let i1 = i0 + 1;
                        let i2 = i0 + vertex_width;
                        let i3 = i2 + 1;
                        indices.push(i0);
                        indices.push(i1);
                        indices.push(i2);
                        indices.push(i1);
                        indices.push(i3);
                        indices.push(i2);
                    }
                }

                let triangle_count = indices.len() / 3;
                total_vertex_count += vertex_count;
                total_triangle_count += triangle_count;

                chunks.push(TerrainChunk {
                    chunk_x: cx,
                    chunk_y: cy,
                    start_gx,
                    start_gy,
                    vertex_width,
                    vertex_height,
                    positions,
                    normals,
                    uvs,
                    indices,
                });
            }
        }

        TerrainMeshData {
            chunks_x,
            chunks_y,
            chunks,
            total_vertex_count,
            total_triangle_count,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainChunk {
    pub chunk_x: u32,
    pub chunk_y: u32,
    pub start_gx: u32,
    pub start_gy: u32,
    pub vertex_width: u32,
    pub vertex_height: u32,
    pub positions: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMeshData {
    pub chunks_x: u32,
    pub chunks_y: u32,
    pub chunks: Vec<TerrainChunk>,
    pub total_vertex_count: usize,
    pub total_triangle_count: usize,
}

#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct MapView {
    terrain: Option<TerrainMap>,
    last_error: String,
    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for MapView {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            terrain: None,
            last_error: String::new(),
            base,
        }
    }
}

impl MapView {
    fn build_terrain_mesh(terrain: &TerrainMap) -> Gd<ArrayMesh> {
        let mesh_data = terrain.build_mesh_data();
        let mut mesh = ArrayMesh::new_gd();
        for chunk in &mesh_data.chunks {
            let mut arrays = VarArray::default();
            arrays.resize(
                usize::try_from(ArrayType::MAX.ord()).unwrap_or(0),
                &Variant::nil(),
            );

            let positions: PackedVector3Array = chunk
                .positions
                .iter()
                .map(|position| {
                    Vector3::new(position[0] as f32, position[1] as f32, position[2] as f32)
                })
                .collect();
            let normals: PackedVector3Array = chunk
                .normals
                .iter()
                .map(|normal| Vector3::new(normal[0] as f32, normal[1] as f32, normal[2] as f32))
                .collect();
            let uvs: PackedVector2Array = chunk
                .uvs
                .iter()
                .map(|uv| Vector2::new(uv[0] as f32, uv[1] as f32))
                .collect();
            let indices: PackedInt32Array = chunk
                .indices
                .iter()
                .map(|index| i32::try_from(*index).unwrap_or(0))
                .collect();

            let vertex_slot = usize::try_from(ArrayType::VERTEX.ord()).unwrap_or(0);
            let vertex_value = positions.to_variant();
            arrays.set(vertex_slot, &vertex_value);

            let normal_slot = usize::try_from(ArrayType::NORMAL.ord()).unwrap_or(0);
            let normal_value = normals.to_variant();
            arrays.set(normal_slot, &normal_value);

            let uv_slot = usize::try_from(ArrayType::TEX_UV.ord()).unwrap_or(0);
            let uv_value = uvs.to_variant();
            arrays.set(uv_slot, &uv_value);

            let index_slot = usize::try_from(ArrayType::INDEX.ord()).unwrap_or(0);
            let index_value = indices.to_variant();
            arrays.set(index_slot, &index_value);

            mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
        }
        mesh
    }

    fn build_water_mesh(terrain: &TerrainMap) -> Result<Gd<ArrayMesh>, MapViewError> {
        let mut mesh = ArrayMesh::new_gd();
        for polygon in terrain.water_polygons() {
            let mut polygon_2d = PackedVector2Array::default();
            for point in &polygon.points {
                polygon_2d.push(Vector2::new(point[0] as f32, -point[1] as f32));
            }
            let triangulated = Geometry2D::singleton().triangulate_polygon(&polygon_2d);
            if triangulated.len() < 3 || triangulated.len() % 3 != 0 {
                return Err(MapViewError::InvalidMap);
            }
            for index in triangulated.as_slice() {
                if *index < 0 {
                    return Err(MapViewError::InvalidMap);
                }
                let index_usize = usize::try_from(*index).map_err(|_| MapViewError::InvalidMap)?;
                if index_usize >= polygon.points.len() {
                    return Err(MapViewError::InvalidMap);
                }
            }

            let mut positions = PackedVector3Array::default();
            let mut normals = PackedVector3Array::default();
            let mut uvs = PackedVector2Array::default();
            for point in &polygon.points {
                positions.push(Vector3::new(
                    point[0] as f32,
                    polygon.surface_z as f32,
                    -point[1] as f32,
                ));
                normals.push(Vector3::new(0.0, 1.0, 0.0));
                uvs.push(Vector2::new(point[0] as f32 / 40.0, point[1] as f32 / 40.0));
            }

            let mut emitted_triangles = 0usize;
            let mut output_indices = Vec::new();
            let tri_indices = triangulated.as_slice();
            let mut i = 0usize;
            while i + 2 < tri_indices.len() {
                let a = tri_indices[i] as usize;
                let b = tri_indices[i + 1] as usize;
                let c = tri_indices[i + 2] as usize;
                i += 3;

                let va = positions[a];
                let vb = positions[b];
                let vc = positions[c];
                let cross_y = (vb.x - va.x) * (vc.z - va.z) - (vb.z - va.z) * (vc.x - va.x);
                if cross_y == 0.0 {
                    continue;
                }
                let (index_b, index_c) = if cross_y > 0.0 { (c, b) } else { (b, c) };
                output_indices.push(i32::try_from(a).unwrap_or(0));
                output_indices.push(i32::try_from(index_b).unwrap_or(0));
                output_indices.push(i32::try_from(index_c).unwrap_or(0));
                emitted_triangles += 1;
            }

            if emitted_triangles == 0 {
                return Err(MapViewError::InvalidMap);
            }

            let mut arrays = VarArray::default();
            arrays.resize(
                usize::try_from(ArrayType::MAX.ord()).unwrap_or(0),
                &Variant::nil(),
            );
            let vertex_slot = usize::try_from(ArrayType::VERTEX.ord()).unwrap_or(0);
            let vertex_value = positions.to_variant();
            arrays.set(vertex_slot, &vertex_value);

            let normal_slot = usize::try_from(ArrayType::NORMAL.ord()).unwrap_or(0);
            let normal_value = normals.to_variant();
            arrays.set(normal_slot, &normal_value);

            let uv_slot = usize::try_from(ArrayType::TEX_UV.ord()).unwrap_or(0);
            let uv_value = uvs.to_variant();
            arrays.set(uv_slot, &uv_value);

            let packed_indices: PackedInt32Array = output_indices.iter().copied().collect();
            let index_slot = usize::try_from(ArrayType::INDEX.ord()).unwrap_or(0);
            let index_value = packed_indices.to_variant();
            arrays.set(index_slot, &index_value);

            mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
        }
        Ok(mesh)
    }

    fn ensure_mesh_child(&mut self, name: &str) -> Gd<MeshInstance3D> {
        if let Some(existing) = self.base().try_get_node_as::<MeshInstance3D>(name) {
            return existing;
        }
        let mut node = MeshInstance3D::new_alloc();
        node.set_name(name);
        self.base_mut().add_child(&node);
        node
    }
}

#[godot_api]
impl MapView {
    #[func]
    pub fn load_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool {
        let map_id = map_id.to_string();
        let map = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => {
                    self.last_error = MapViewError::MissingDatabase.to_string();
                    return false;
                }
                Some(db) => match db.map(map_id.as_str()) {
                    None => {
                        self.last_error = MapViewError::MissingMap.to_string();
                        return false;
                    }
                    Some(found) => found.clone(),
                },
            }
        };

        let terrain = match TerrainMap::from_map(&map) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };

        let terrain_mesh = Self::build_terrain_mesh(&terrain);
        let water_mesh = match Self::build_water_mesh(&terrain) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };

        self.terrain = Some(terrain);
        let terrain_mesh_gd: Gd<Mesh> = terrain_mesh.upcast();
        let mut terrain_child = self.ensure_mesh_child("TerrainMesh");
        terrain_child.set_mesh(&terrain_mesh_gd);

        let water_mesh_gd: Gd<Mesh> = water_mesh.upcast();
        let mut water_child = self.ensure_mesh_child("WaterMesh");
        water_child.set_mesh(&water_mesh_gd);
        self.last_error.clear();
        true
    }

    #[func]
    pub fn has_map(&self) -> bool {
        self.terrain.is_some()
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    #[func]
    pub fn get_map_width(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| i64::from(terrain.width()))
            .unwrap_or(0)
    }

    #[func]
    pub fn get_map_height(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| i64::from(terrain.height()))
            .unwrap_or(0)
    }

    #[func]
    pub fn get_map_border(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| i64::from(terrain.border()))
            .unwrap_or(0)
    }

    #[func]
    pub fn get_bounds_width_world(&self) -> f64 {
        self.terrain
            .as_ref()
            .map(TerrainMap::bounds_width_world)
            .unwrap_or(0.0)
    }

    #[func]
    pub fn get_bounds_height_world(&self) -> f64 {
        self.terrain
            .as_ref()
            .map(TerrainMap::bounds_height_world)
            .unwrap_or(0.0)
    }

    #[func]
    pub fn height_at_world(&self, x: f64, y: f64) -> f64 {
        self.terrain
            .as_ref()
            .map(|terrain| terrain.height_at_world(x, y))
            .unwrap_or(0.0)
    }

    #[func]
    pub fn get_chunk_count(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| {
                i64::try_from(terrain.build_mesh_data().chunks.len()).unwrap_or(i64::MAX)
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn get_total_vertex_count(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| {
                i64::try_from(terrain.build_mesh_data().total_vertex_count).unwrap_or(i64::MAX)
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn get_total_triangle_count(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| {
                i64::try_from(terrain.build_mesh_data().total_triangle_count).unwrap_or(i64::MAX)
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn get_water_polygon_count(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| i64::try_from(terrain.water_polygons().len()).unwrap_or(i64::MAX))
            .unwrap_or(0)
    }

    #[func]
    pub fn get_water_vertex_count(&self) -> i64 {
        self.terrain
            .as_ref()
            .map(|terrain| {
                let count: usize = terrain
                    .water_polygons()
                    .iter()
                    .map(|p| p.points.len())
                    .sum();
                i64::try_from(count).unwrap_or(i64::MAX)
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn get_water_triangle_count(&self) -> i64 {
        match &self.terrain {
            None => 0,
            Some(terrain) => match Self::build_water_mesh(terrain) {
                Ok(mesh) => {
                    let mut total = 0usize;
                    for surface in 0..mesh.get_surface_count() {
                        let index_len =
                            usize::try_from(mesh.surface_get_array_index_len(surface)).unwrap_or(0);
                        total += index_len / 3;
                    }
                    i64::try_from(total).unwrap_or(i64::MAX)
                }
                Err(_) => 0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUSTBOWL_BYTES: &[u8] =
        include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data");
    const EMERALD_BYTES: &[u8] =
        include_bytes!("../../lc-data/tests/fixtures/data/maps/emerald_crossing.data");

    fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) -> Result<(), String> {
        if !actual.is_finite() || (actual - expected).abs() > tolerance {
            return Err(format!(
                "{label}: expected {expected}, got {actual} (tolerance {tolerance})"
            ));
        }
        Ok(())
    }

    fn parse_dustbowl() -> Result<MapData, String> {
        serde_json::from_slice(DUSTBOWL_BYTES).map_err(|error| error.to_string())
    }

    fn parse_emerald() -> Result<MapData, String> {
        serde_json::from_slice(EMERALD_BYTES).map_err(|error| error.to_string())
    }

    fn synthetic_map(
        width: i64,
        height: i64,
        border: i64,
        playable_width: i64,
        playable_height: i64,
        heights: Vec<u8>,
    ) -> Result<MapData, String> {
        let mut map = parse_dustbowl()?;
        map.width = width;
        map.height = height;
        map.border = border;
        map.playable_width = playable_width;
        map.playable_height = playable_height;
        map.heights = heights;
        map.initial_camera.x = "0".to_string();
        map.initial_camera.y = "0".to_string();
        map.initial_camera.z = "0".to_string();
        Ok(map)
    }

    #[test]
    fn terrain_map_from_dustbowl_matches_geometry_and_heights() -> Result<(), String> {
        let map = parse_dustbowl()?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        assert_eq!(terrain.width(), 180);
        assert_eq!(terrain.height(), 180);
        assert_eq!(terrain.border(), 10);
        assert_eq!(terrain.playable_width(), 160);
        assert_eq!(terrain.playable_height(), 160);
        assert_eq!(terrain.bounds_width_world(), 1600.0);
        assert_eq!(terrain.bounds_height_world(), 1600.0);
        assert!(terrain.water_polygons().is_empty());

        let samples = [
            (0.0, 0.0, 52.5),
            (5.0, 5.0, 52.03125),
            (800.0, 800.0, 30.0),
            (1600.0, 1600.0, 51.25),
            (1600.0, 0.0, 55.0),
            (0.0, 1600.0, 52.5),
            (50.0, 1525.0, 44.0625),
            (850.0, 725.0, 30.0),
            (-500.0, -500.0, 69.375),
            (5000.0, 5000.0, 67.5),
        ];
        for (x, y, expected) in samples {
            assert_close(
                terrain.height_at_world(x, y),
                expected,
                1e-9,
                &format!("height({x},{y})"),
            )?;
        }

        let h_a = terrain.height_at_world(0.0, 0.0);
        let h_b = terrain.height_at_world(800.0, 800.0);
        let h_c = terrain.height_at_world(1600.0, 1600.0);
        assert!(h_a != h_b && h_a != h_c && h_b != h_c);
        Ok(())
    }

    #[test]
    fn terrain_map_from_map_rejects_malformed_maps_and_water() -> Result<(), String> {
        let map = parse_dustbowl()?;
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.heights.pop();
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.width = 0;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.height = 0;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.border = -1;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.playable_width = 0;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.playable_height = 1;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.border = 9;
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.height_scale = "0.5".to_string();
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.world_xy_factor = "20".to_string();
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.width = 513;
        broken.height = 513;
        broken.border = 10;
        broken.playable_width = 493;
        broken.playable_height = 493;
        broken.heights = vec![0_u8; 513 * 513];
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.initial_camera.x = "1e2".to_string();
        assert_eq!(TerrainMap::from_map(&broken), Err(MapViewError::InvalidMap));
        assert!(TerrainMap::from_map(&map).is_ok());

        // Water cases on emerald clone.
        let emerald = parse_emerald()?;
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points = poly.points[..2].to_vec();
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points = vec![[0, 0, 24]; 4097];
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        for _ in 0..256 {
            water_case
                .water_polygons
                .push(water_case.water_polygons[0].clone());
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][0] = 1_000_000_001;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][0] = -1_000_000_001;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][1] = 1_000_000_001;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][0] = i64::MIN;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][2] = 1_000_000_001;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][2] = i64::MIN;
        }
        assert_eq!(
            TerrainMap::from_map(&water_case),
            Err(MapViewError::InvalidMap)
        );
        assert!(TerrainMap::from_map(&emerald).is_ok());

        for bad in ["", "1e2", "1000001", "-1000001"] {
            let mut water_case = emerald.clone();
            if let Some(poly) = water_case.water_polygons.get_mut(0) {
                poly.surface_z = bad.to_string();
            }
            assert_eq!(
                TerrainMap::from_map(&water_case),
                Err(MapViewError::InvalidMap)
            );
            assert!(TerrainMap::from_map(&emerald).is_ok());
        }

        // Positive boundary counter-cases.
        assert!(TerrainMap::from_map(&emerald).is_ok());

        let mut water_case = emerald.clone();
        for _ in 0..255 {
            water_case
                .water_polygons
                .push(water_case.water_polygons[0].clone());
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points = (0..4096)
                .map(|i| if i % 2 == 0 { [0, 0, 24] } else { [1, 1, 24] })
                .collect();
            poly.surface_z = "0".to_string();
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][0] = 1_000_000_000;
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][0] = -1_000_000_000;
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][1] = -1_000_000_000;
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][2] = 1_000_000_000;
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.points[0][2] = -1_000_000_000;
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.surface_z = "1000000".to_string();
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.surface_z = "-1000000".to_string();
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        let mut water_case = emerald.clone();
        if let Some(poly) = water_case.water_polygons.get_mut(0) {
            poly.surface_z = "24.0".to_string();
        }
        assert!(TerrainMap::from_map(&water_case).is_ok());

        Ok(())
    }

    #[test]
    fn terrain_chunk_layout_dustbowl_exact() -> Result<(), String> {
        let map = parse_dustbowl()?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks_x, 6);
        assert_eq!(mesh.chunks_y, 6);
        assert_eq!(mesh.chunks.len(), 36);
        assert_eq!(mesh.total_vertex_count, 34225);
        assert_eq!(mesh.total_triangle_count, 64082);

        let chunk0 = &mesh.chunks[0];
        assert_eq!(chunk0.chunk_x, 0);
        assert_eq!(chunk0.chunk_y, 0);
        assert_eq!(chunk0.start_gx, 0);
        assert_eq!(chunk0.start_gy, 0);
        assert_eq!(chunk0.vertex_width, 33);
        assert_eq!(chunk0.vertex_height, 33);
        assert_eq!(chunk0.positions.len(), 1089);
        assert_eq!(chunk0.indices.len(), 6144);

        let chunk5 = &mesh.chunks[5];
        assert_eq!(chunk5.chunk_x, 5);
        assert_eq!(chunk5.chunk_y, 0);
        assert_eq!(chunk5.start_gx, 160);
        assert_eq!(chunk5.start_gy, 0);
        assert_eq!(chunk5.vertex_width, 20);
        assert_eq!(chunk5.vertex_height, 33);
        assert_eq!(chunk5.positions.len(), 660);
        assert_eq!(chunk5.indices.len(), 3648);

        let chunk30 = &mesh.chunks[30];
        assert_eq!(chunk30.chunk_x, 0);
        assert_eq!(chunk30.chunk_y, 5);
        assert_eq!(chunk30.vertex_width, 33);
        assert_eq!(chunk30.vertex_height, 20);
        assert_eq!(chunk30.positions.len(), 660);
        assert_eq!(chunk30.indices.len(), 3648);

        let chunk35 = &mesh.chunks[35];
        assert_eq!(chunk35.chunk_x, 5);
        assert_eq!(chunk35.chunk_y, 5);
        assert_eq!(chunk35.start_gx, 160);
        assert_eq!(chunk35.start_gy, 160);
        assert_eq!(chunk35.vertex_width, 20);
        assert_eq!(chunk35.vertex_height, 20);
        assert_eq!(chunk35.positions.len(), 400);
        assert_eq!(chunk35.indices.len(), 2166);

        for chunk in &mesh.chunks {
            assert_eq!(
                chunk.positions.len(),
                (chunk.vertex_width * chunk.vertex_height) as usize
            );
            assert_eq!(chunk.normals.len(), chunk.positions.len());
            assert_eq!(chunk.uvs.len(), chunk.positions.len());
            assert_eq!(
                chunk.indices.len(),
                ((chunk.vertex_width - 1) * (chunk.vertex_height - 1) * 6) as usize
            );
            for index in &chunk.indices {
                assert!((*index as usize) < chunk.positions.len());
            }
            assert_eq!(chunk.start_gx, chunk.chunk_x * 32);
            assert_eq!(chunk.start_gy, chunk.chunk_y * 32);
        }

        for cy in 0..mesh.chunks_y {
            for cx in 0..mesh.chunks_x {
                let expected_index = (cy * mesh.chunks_x + cx) as usize;
                assert_eq!(mesh.chunks[expected_index].chunk_x, cx);
                assert_eq!(mesh.chunks[expected_index].chunk_y, cy);
            }
        }
        Ok(())
    }

    #[test]
    fn terrain_chunk_vertex_positions_and_uvs_apply_border_exact() -> Result<(), String> {
        let map = parse_dustbowl()?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();

        let chunk0 = &mesh.chunks[0];
        assert_eq!(chunk0.positions[0], [-100.0, 69.375, 100.0]);
        assert_close(chunk0.positions[340][0], 0.0, 1e-9, "p340 x")?;
        assert_close(chunk0.positions[340][1], 52.5, 1e-9, "p340 y")?;
        assert_close(chunk0.positions[340][2], 0.0, 1e-9, "p340 z")?;

        let chunk14 = &mesh.chunks[14];
        assert_eq!(chunk14.vertex_width, 33);
        assert_eq!(chunk14.vertex_height, 33);
        assert_close(chunk14.positions[884][0], 800.0, 1e-9, "p884 x")?;
        assert_close(chunk14.positions[884][1], 30.0, 1e-9, "p884 y")?;
        assert_close(chunk14.positions[884][2], -800.0, 1e-9, "p884 z")?;

        let chunk35 = &mesh.chunks[35];
        assert_close(chunk35.positions[399][0], 1690.0, 1e-9, "p399 x")?;
        assert_close(chunk35.positions[399][1], 67.5, 1e-9, "p399 y")?;
        assert_close(chunk35.positions[399][2], -1690.0, 1e-9, "p399 z")?;

        assert_eq!(chunk0.uvs[0], [-2.5, -2.5]);
        assert_close(chunk0.uvs[340][0], 0.0, 1e-9, "uv340 x")?;
        assert_close(chunk0.uvs[340][1], 0.0, 1e-9, "uv340 y")?;
        assert_close(chunk14.uvs[884][0], 20.0, 1e-9, "uv884 x")?;
        assert_close(chunk14.uvs[884][1], 20.0, 1e-9, "uv884 y")?;
        assert_close(chunk35.uvs[399][0], 42.25, 1e-9, "uv399 x")?;
        assert_close(chunk35.uvs[399][1], 42.25, 1e-9, "uv399 y")?;

        assert!(chunk0.positions[0][1] != chunk14.positions[884][1]);
        assert!(chunk0.positions[0][0] != chunk14.positions[884][0]);
        assert!(chunk0.positions[0][2] != chunk14.positions[884][2]);
        Ok(())
    }

    #[test]
    fn terrain_chunk_normals_match_height_gradient_fixtures() -> Result<(), String> {
        let map = parse_dustbowl()?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        let chunk0 = &mesh.chunks[0];
        let chunk14 = &mesh.chunks[14];
        let chunk35 = &mesh.chunks[35];

        let expected_340 = [
            0.09293673162131846,
            0.9913251372940636,
            -0.09293673162131846,
        ];
        for (i, value) in expected_340.iter().enumerate() {
            assert_close(chunk0.normals[340][i], *value, 1e-9, "normal 340")?;
        }

        let idx_373 = 11 * 33 + 10;
        let expected_373 = [0.18428853505018536, 0.9828721869343219, 0.0];
        for (i, value) in expected_373.iter().enumerate() {
            assert_close(chunk0.normals[idx_373][i], *value, 1e-9, "normal 373")?;
        }

        let idx_341 = 10 * 33 + 11;
        let expected_341 = [0.0, 0.9828721869343219, -0.18428853505018536];
        for (i, value) in expected_341.iter().enumerate() {
            assert_close(chunk0.normals[idx_341][i], *value, 1e-9, "normal 341")?;
        }

        let expected_884 = [0.0, 1.0, 0.0];
        for (i, value) in expected_884.iter().enumerate() {
            assert_close(chunk14.normals[884][i], *value, 1e-9, "normal 884")?;
        }

        for (normal, label) in [
            (&chunk0.normals[0], "normal 0,0"),
            (&chunk35.normals[399], "normal 179,179"),
        ] {
            for (i, value) in expected_884.iter().enumerate() {
                assert_close(normal[i], *value, 1e-9, label)?;
            }
        }

        for normal in [
            &chunk0.normals[340],
            &chunk0.normals[idx_373],
            &chunk0.normals[idx_341],
            &chunk14.normals[884],
            &chunk0.normals[0],
            &chunk35.normals[399],
        ] {
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            assert_close(length, 1.0, 1e-12, "normal length")?;
        }
        Ok(())
    }

    #[test]
    fn terrain_chunk_indices_winding_and_synthetic_two_by_two() -> Result<(), String> {
        let map = synthetic_map(2, 2, 0, 2, 2, vec![0, 0, 0, 0])?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks.len(), 1);
        let chunk = &mesh.chunks[0];
        assert_eq!(chunk.vertex_width, 2);
        assert_eq!(chunk.vertex_height, 2);
        assert_eq!(
            chunk.positions,
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 0.0, -10.0],
                [10.0, 0.0, -10.0]
            ]
        );
        assert_eq!(
            chunk.uvs,
            vec![[0.0, 0.0], [0.25, 0.0], [0.0, 0.25], [0.25, 0.25]]
        );
        assert_eq!(chunk.indices, vec![0, 1, 2, 1, 3, 2]);
        for triangle in chunk.indices.chunks(3) {
            let a = &chunk.positions[triangle[0] as usize];
            let b = &chunk.positions[triangle[1] as usize];
            let c = &chunk.positions[triangle[2] as usize];
            let cross_y = (b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0]);
            assert!(cross_y < 0.0);
        }
        for normal in &chunk.normals {
            assert_eq!(*normal, [0.0, 1.0, 0.0]);
        }

        let map = synthetic_map(1, 1, 0, 1, 1, vec![7])?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert!(mesh.chunks.is_empty());
        assert_eq!(mesh.total_vertex_count, 0);
        assert_eq!(mesh.total_triangle_count, 0);
        assert_close(terrain.height_at_world(0.0, 0.0), 4.375, 1e-9, "1x1 height")?;
        Ok(())
    }

    #[test]
    fn terrain_synthetic_slope_normals_are_exact() -> Result<(), String> {
        let map = synthetic_map(3, 3, 0, 3, 3, vec![0, 10, 20, 0, 10, 20, 0, 10, 20])?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks.len(), 1);
        let chunk = &mesh.chunks[0];
        assert_eq!(chunk.vertex_width, 3);
        assert_eq!(chunk.vertex_height, 3);
        assert_eq!(chunk.positions[0], [0.0, 0.0, 0.0]);
        assert_eq!(chunk.positions[1], [10.0, 6.25, 0.0]);
        assert_eq!(chunk.positions[2], [20.0, 12.5, 0.0]);
        assert_eq!(chunk.positions[3], [0.0, 0.0, -10.0]);
        assert_eq!(chunk.positions[4], [10.0, 6.25, -10.0]);
        assert_eq!(chunk.positions[5], [20.0, 12.5, -10.0]);

        let center_normal = [
            chunk.normals[4][0],
            chunk.normals[4][1],
            chunk.normals[4][2],
        ];
        let expected_center = [-0.52999894000318, 0.847998304005088, 0.0];
        for (i, value) in expected_center.iter().enumerate() {
            assert_close(center_normal[i], *value, 1e-9, "center normal")?;
        }

        let edge_normal = [
            chunk.normals[2][0],
            chunk.normals[2][1],
            chunk.normals[2][2],
        ];
        let expected_edge = [-0.2982749931359468, 0.9544799780350297, 0.0];
        for (i, value) in expected_edge.iter().enumerate() {
            assert_close(edge_normal[i], *value, 1e-9, "edge normal")?;
        }

        for normal in &chunk.normals {
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            assert_close(length, 1.0, 1e-12, "normal length")?;
        }

        let mut distinct = 1usize;
        for i in 1..chunk.normals.len() {
            if chunk.normals[i] != chunk.normals[0] {
                distinct += 1;
                break;
            }
        }
        assert!(distinct >= 2);
        Ok(())
    }

    #[test]
    fn terrain_chunk_seams_share_positions_normals_and_uvs() -> Result<(), String> {
        let map = synthetic_map(65, 33, 0, 65, 33, vec![0; 65 * 33])?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks_x, 2);
        assert_eq!(mesh.chunks_y, 1);
        assert_eq!(mesh.chunks.len(), 2);
        assert_eq!(mesh.chunks[0].vertex_width, 33);
        assert_eq!(mesh.chunks[0].vertex_height, 33);
        assert_eq!(mesh.chunks[1].vertex_width, 33);
        assert_eq!(mesh.chunks[1].vertex_height, 33);
        assert_eq!(mesh.total_vertex_count, 2 * 33 * 33);

        let left = &mesh.chunks[0];
        let right = &mesh.chunks[1];
        assert_eq!(right.start_gx, 32);
        for ly in 0..33_u32 {
            let left_index = (ly * 33 + 32) as usize;
            let right_index = (ly * 33) as usize;
            for component in 0..3 {
                assert_close(
                    left.positions[left_index][component],
                    right.positions[right_index][component],
                    1e-12,
                    "seam position",
                )?;
                assert_close(
                    left.normals[left_index][component],
                    right.normals[right_index][component],
                    1e-12,
                    "seam normal",
                )?;
            }
            for component in 0..2 {
                assert_close(
                    left.uvs[left_index][component],
                    right.uvs[right_index][component],
                    1e-12,
                    "seam uv",
                )?;
            }
        }
        Ok(())
    }

    #[test]
    fn terrain_large_512_map_is_bounded_and_exact() -> Result<(), String> {
        let map = synthetic_map(512, 512, 0, 512, 512, vec![0; 512 * 512])?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks_x, 16);
        assert_eq!(mesh.chunks_y, 16);
        assert_eq!(mesh.chunks.len(), 256);
        assert_eq!(mesh.chunks[0].vertex_width, 33);
        assert_eq!(mesh.chunks[0].vertex_height, 33);

        let last_chunk = &mesh.chunks[255];
        assert_eq!(last_chunk.chunk_x, 15);
        assert_eq!(last_chunk.chunk_y, 15);
        assert_eq!(last_chunk.start_gx, 480);
        assert_eq!(last_chunk.start_gy, 480);
        assert_eq!(last_chunk.vertex_width, 32);
        assert_eq!(last_chunk.vertex_height, 32);

        assert_eq!(mesh.total_vertex_count, 277729);
        assert_eq!(mesh.total_triangle_count, 522242);

        let last_vertex_index = last_chunk.positions.len() - 1;
        assert_close(
            last_chunk.positions[last_vertex_index][0],
            5110.0,
            1e-9,
            "last vertex x",
        )?;
        assert_close(
            last_chunk.positions[last_vertex_index][1],
            0.0,
            1e-9,
            "last vertex y",
        )?;
        assert_close(
            last_chunk.positions[last_vertex_index][2],
            -5110.0,
            1e-9,
            "last vertex z",
        )?;

        for chunk in &mesh.chunks {
            assert!(chunk.vertex_width >= 1 && chunk.vertex_width <= 33);
            assert!(chunk.vertex_height >= 1 && chunk.vertex_height <= 33);
            assert_eq!(
                chunk.positions.len(),
                (chunk.vertex_width * chunk.vertex_height) as usize
            );
            for index in &chunk.indices {
                assert!((*index as usize) < chunk.positions.len());
            }
        }

        assert_close(
            terrain.height_at_world(5110.0, 5110.0),
            0.0,
            1e-9,
            "large height",
        )?;
        Ok(())
    }

    #[test]
    fn terrain_water_polygons_validate_and_project_exactly() -> Result<(), String> {
        let map = parse_emerald()?;
        let terrain = TerrainMap::from_map(&map).map_err(|error| error.to_string())?;
        assert_eq!(terrain.water_polygons().len(), 1);
        let polygon = &terrain.water_polygons()[0];
        assert_eq!(polygon.name, "WaterArea_River");
        assert_eq!(
            polygon.points,
            vec![[0.0, 700.0], [1600.0, 700.0], [1600.0, 900.0], [0.0, 900.0]]
        );
        assert_eq!(polygon.surface_z, 24.0);
        assert_close(
            terrain.height_at_world(800.0, 800.0),
            21.25,
            1e-9,
            "emerald height",
        )?;

        let mesh = terrain.build_mesh_data();
        assert_eq!(mesh.chunks.len(), 36);
        assert_eq!(mesh.total_vertex_count, 34225);
        assert_eq!(mesh.total_triangle_count, 64082);

        assert_eq!(
            MapViewError::InvalidMap.to_string(),
            "invalid map data for terrain view"
        );
        assert_eq!(
            MapViewError::MissingDatabase.to_string(),
            "data catalog has no loaded database"
        );
        assert_eq!(MapViewError::MissingMap.to_string(), "map not found");

        fn assert_error<T: std::error::Error>() {}
        assert_error::<MapViewError>();

        Ok(())
    }
}
