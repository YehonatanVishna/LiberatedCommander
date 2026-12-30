// SPDX-License-Identifier: GPL-3.0-or-later
//! Map-derived `PathGrid` and `ShroudGrid` construction from `lc_data::MapData`.

use std::cmp::Ordering;

use lc_data::{MapData, WaterPolygonDef};

use crate::path_grid::{MAX_PATH_GRID_DIMENSION, PathGrid, PathGridError, PathTerrain};
use crate::shroud::{MAX_SHROUD_GRID_DIMENSION, MAX_SHROUD_PLAYERS, ShroudError, ShroudGrid};

pub const MAP_XY_FACTOR_STR: &str = "10";
pub const MAP_HEIGHT_SCALE_STR: &str = "0.625";
pub const MAP_HEIGHT_SCALE_NUM: i128 = 5; // exact 0.625 = 5/8
pub const MAP_HEIGHT_SCALE_DEN: i128 = 8;
pub const MAP_PATH_CELLS_PER_SHROUD_CELL: u32 = 4; // 40.0 / 10.0
// Exact (max_h - min_h) * 5/8 > 9.8 <=> 25 * delta > 392 <=> delta >= 16.
pub const MAP_CLIFF_DELTA_HEIGHT_THRESHOLD: u8 = 16;
pub const MAX_MAP_WATER_POLYGONS: usize = 256;
pub const MAX_MAP_WATER_POLYGON_POINTS: usize = 4_096;
pub const MAX_MAP_WATER_COORD_ABS: i64 = 1_000_000_000;

const MAP_XY_FACTOR_I64: i64 = 10;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapLoadError {
    InvalidDimensions,
    InvalidHeightsLength,
    UnsupportedScale,
    InvalidWaterPolygon,
    TooManyWaterPolygons,
    InvalidPlayerCount,
    PathGridFailed(PathGridError),
    ShroudGridFailed(ShroudError),
}

impl std::fmt::Display for MapLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::InvalidDimensions => "invalid map dimensions",
            Self::InvalidHeightsLength => "map heights length does not match dimensions",
            Self::UnsupportedScale => "unsupported map world_xy_factor or height_scale",
            Self::InvalidWaterPolygon => "invalid map water polygon",
            Self::TooManyWaterPolygons => "map contains too many water polygons",
            Self::InvalidPlayerCount => "invalid player count for map shroud grid",
            Self::PathGridFailed(err) => return write!(f, "path grid build failed: {err}"),
            Self::ShroudGridFailed(err) => return write!(f, "shroud grid build failed: {err}"),
        };
        f.write_str(msg)
    }
}

impl std::error::Error for MapLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::PathGridFailed(err) => Some(err),
            Self::ShroudGridFailed(err) => Some(err),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct ValidatedMapGeometry {
    playable_width: u32,
    playable_height: u32,
    border: u32,
    width: u32,
    height: u32,
}

struct PreparedWaterPolygon<'a> {
    points: &'a [[i64; 3]],
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
    surface_z: i64,
}

pub fn shroud_dimensions_for_playable(
    playable_width: u32,
    playable_height: u32,
) -> Result<(u32, u32), MapLoadError> {
    if playable_width == 0
        || playable_height == 0
        || playable_width > MAX_PATH_GRID_DIMENSION
        || playable_height > MAX_PATH_GRID_DIMENSION
    {
        return Err(MapLoadError::InvalidDimensions);
    }
    let sw = playable_width.div_ceil(MAP_PATH_CELLS_PER_SHROUD_CELL);
    let sh = playable_height.div_ceil(MAP_PATH_CELLS_PER_SHROUD_CELL);
    if sw > MAX_SHROUD_GRID_DIMENSION || sh > MAX_SHROUD_GRID_DIMENSION {
        return Err(MapLoadError::InvalidDimensions);
    }
    Ok((sw, sh))
}

pub const fn is_cliff_cell_heights(h00: u8, h10: u8, h01: u8, h11: u8) -> bool {
    let mut min_h = h00;
    if h10 < min_h {
        min_h = h10;
    }
    if h01 < min_h {
        min_h = h01;
    }
    if h11 < min_h {
        min_h = h11;
    }
    let mut max_h = h00;
    if h10 > max_h {
        max_h = h10;
    }
    if h01 > max_h {
        max_h = h01;
    }
    if h11 > max_h {
        max_h = h11;
    }
    max_h.saturating_sub(min_h) >= MAP_CLIFF_DELTA_HEIGHT_THRESHOLD
}

/// Exact 128x128 -> 256-bit unsigned product returning `(hi, lo)`.
fn mul_u128_wide(x: u128, y: u128) -> (u128, u128) {
    let mask = u128::from(u64::MAX);
    let x_lo = x & mask;
    let x_hi = x >> 64;
    let y_lo = y & mask;
    let y_hi = y >> 64;

    let p0 = x_lo.wrapping_mul(y_lo);
    let p1 = x_lo.wrapping_mul(y_hi);
    let p2 = x_hi.wrapping_mul(y_lo);
    let p3 = x_hi.wrapping_mul(y_hi);

    let mid = (p0 >> 64).wrapping_add(p1 & mask).wrapping_add(p2 & mask);
    let lo = (p0 & mask) | (mid << 64);
    let hi = p3
        .wrapping_add(p1 >> 64)
        .wrapping_add(p2 >> 64)
        .wrapping_add(mid >> 64);
    (hi, lo)
}

/// Exact comparison of `a * b` against `c * d` over all `i128` inputs without overflow.
fn cmp_i128_product(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    if let (Some(lhs), Some(rhs)) = (a.checked_mul(b), c.checked_mul(d)) {
        return lhs.cmp(&rhs);
    }
    let lhs_zero = a == 0 || b == 0;
    let rhs_zero = c == 0 || d == 0;
    let lhs_neg = !lhs_zero && ((a < 0) ^ (b < 0));
    let rhs_neg = !rhs_zero && ((c < 0) ^ (d < 0));
    let lhs_sign: i8 = if lhs_zero {
        0
    } else if lhs_neg {
        -1
    } else {
        1
    };
    let rhs_sign: i8 = if rhs_zero {
        0
    } else if rhs_neg {
        -1
    } else {
        1
    };
    match lhs_sign.cmp(&rhs_sign) {
        Ordering::Equal => {}
        ord => return ord,
    }
    if lhs_sign == 0 {
        return Ordering::Equal;
    }
    let lhs_mag = mul_u128_wide(a.unsigned_abs(), b.unsigned_abs());
    let rhs_mag = mul_u128_wide(c.unsigned_abs(), d.unsigned_abs());
    let mag_ord = lhs_mag.cmp(&rhs_mag);
    if lhs_neg { mag_ord.reverse() } else { mag_ord }
}

fn point_in_water_polygon_no_aabb(points: &[[i64; 3]], world_x: i64, world_y: i64) -> bool {
    let mut inside = false;
    let len = points.len();
    for i in 0..len {
        let (Some(pt1), Some(pt2)) = (points.get(i), points.get((i + 1) % len)) else {
            break;
        };
        let (x1, y1) = (pt1[0], pt1[1]);
        let (x2, y2) = (pt2[0], pt2[1]);
        if y1 == y2 {
            continue;
        }
        if y1 < world_y && y2 < world_y {
            continue;
        }
        if y1 >= world_y && y2 >= world_y {
            continue;
        }
        if x1 < world_x && x2 < world_x {
            continue;
        }
        let dy = i128::from(y2).wrapping_sub(i128::from(y1));
        let dx = i128::from(x2).wrapping_sub(i128::from(x1));
        let b = i128::from(world_y).wrapping_sub(i128::from(y1));
        let c = i128::from(world_x).wrapping_sub(i128::from(x1));
        let ord = cmp_i128_product(dx, b, c, dy);
        if (dy > 0 && ord != Ordering::Less) || (dy < 0 && ord != Ordering::Greater) {
            inside = !inside;
        }
    }
    inside
}

pub fn point_in_water_polygon(points: &[[i64; 3]], world_x: i64, world_y: i64) -> bool {
    if points.len() < 3 {
        return false;
    }
    let Some(first) = points.first() else {
        return false;
    };
    let mut min_x = first[0];
    let mut max_x = first[0];
    let mut min_y = first[1];
    let mut max_y = first[1];
    if let Some(rest) = points.get(1..) {
        for pt in rest {
            min_x = min_x.min(pt[0]);
            max_x = max_x.max(pt[0]);
            min_y = min_y.min(pt[1]);
            max_y = max_y.max(pt[1]);
        }
    }
    if world_x < min_x || world_x > max_x || world_y < min_y || world_y > max_y {
        return false;
    }
    point_in_water_polygon_no_aabb(points, world_x, world_y)
}

fn validate_map_geometry(map: &MapData) -> Result<ValidatedMapGeometry, MapLoadError> {
    if map.world_xy_factor != MAP_XY_FACTOR_STR || map.height_scale != MAP_HEIGHT_SCALE_STR {
        return Err(MapLoadError::UnsupportedScale);
    }
    let playable_width = u32::try_from(map.playable_width)
        .ok()
        .filter(|v| (1..=MAX_PATH_GRID_DIMENSION).contains(v))
        .ok_or(MapLoadError::InvalidDimensions)?;
    let playable_height = u32::try_from(map.playable_height)
        .ok()
        .filter(|v| (1..=MAX_PATH_GRID_DIMENSION).contains(v))
        .ok_or(MapLoadError::InvalidDimensions)?;
    let border = u32::try_from(map.border)
        .ok()
        .filter(|&v| v <= MAX_PATH_GRID_DIMENSION)
        .ok_or(MapLoadError::InvalidDimensions)?;
    let expected_w = border
        .checked_mul(2)
        .and_then(|b2| playable_width.checked_add(b2))
        .ok_or(MapLoadError::InvalidDimensions)?;
    let expected_h = border
        .checked_mul(2)
        .and_then(|b2| playable_height.checked_add(b2))
        .ok_or(MapLoadError::InvalidDimensions)?;
    let width = u32::try_from(map.width).map_err(|_| MapLoadError::InvalidDimensions)?;
    let height = u32::try_from(map.height).map_err(|_| MapLoadError::InvalidDimensions)?;
    if width != expected_w || height != expected_h {
        return Err(MapLoadError::InvalidDimensions);
    }
    let expected_cells = usize::try_from(expected_w)
        .map_err(|_| MapLoadError::InvalidDimensions)?
        .checked_mul(usize::try_from(expected_h).map_err(|_| MapLoadError::InvalidDimensions)?)
        .ok_or(MapLoadError::InvalidDimensions)?;
    if map.heights.len() != expected_cells {
        return Err(MapLoadError::InvalidHeightsLength);
    }
    Ok(ValidatedMapGeometry {
        playable_width,
        playable_height,
        border,
        width,
        height,
    })
}

fn prepare_water_polygon(wp: &WaterPolygonDef) -> Result<PreparedWaterPolygon<'_>, MapLoadError> {
    if !(3..=MAX_MAP_WATER_POLYGON_POINTS).contains(&wp.points.len()) {
        return Err(MapLoadError::InvalidWaterPolygon);
    }
    let first = wp.points.first().ok_or(MapLoadError::InvalidWaterPolygon)?;
    let mut min_x = first[0];
    let mut max_x = first[0];
    let mut min_y = first[1];
    let mut max_y = first[1];
    let mut max_z = first[2];
    for pt in &wp.points {
        for &coord in pt {
            if !(-MAX_MAP_WATER_COORD_ABS..=MAX_MAP_WATER_COORD_ABS).contains(&coord) {
                return Err(MapLoadError::InvalidWaterPolygon);
            }
        }
        min_x = min_x.min(pt[0]);
        max_x = max_x.max(pt[0]);
        min_y = min_y.min(pt[1]);
        max_y = max_y.max(pt[1]);
        max_z = max_z.max(pt[2]);
    }
    let parsed_z = wp
        .surface_z
        .parse::<i64>()
        .map_err(|_| MapLoadError::InvalidWaterPolygon)?;
    if parsed_z.to_string() != wp.surface_z || parsed_z != max_z {
        return Err(MapLoadError::InvalidWaterPolygon);
    }
    Ok(PreparedWaterPolygon {
        points: &wp.points,
        min_x,
        max_x,
        min_y,
        max_y,
        surface_z: parsed_z,
    })
}

fn sample_height(heights: &[u8], geom: ValidatedMapGeometry, vx: u32, vy: u32) -> u8 {
    let gx = vx
        .saturating_add(geom.border)
        .min(geom.width.saturating_sub(1));
    let gy = vy
        .saturating_add(geom.border)
        .min(geom.height.saturating_sub(1));
    let idx = usize::try_from(gy)
        .ok()
        .and_then(|y| {
            usize::try_from(geom.width)
                .ok()
                .and_then(|w| y.checked_mul(w))
        })
        .and_then(|row| usize::try_from(gx).ok().and_then(|x| row.checked_add(x)));
    idx.and_then(|i| heights.get(i).copied()).unwrap_or(0)
}

pub fn build_path_grid_from_map(map: &MapData) -> Result<PathGrid, MapLoadError> {
    let geom = validate_map_geometry(map)?;
    if map.water_polygons.len() > MAX_MAP_WATER_POLYGONS {
        return Err(MapLoadError::TooManyWaterPolygons);
    }
    let mut prepared_waters = Vec::with_capacity(map.water_polygons.len());
    for wp in &map.water_polygons {
        prepared_waters.push(prepare_water_polygon(wp)?);
    }

    let vw = usize::try_from(geom.playable_width)
        .map_err(|_| MapLoadError::InvalidDimensions)?
        .checked_add(1)
        .ok_or(MapLoadError::InvalidDimensions)?;
    let vh = usize::try_from(geom.playable_height)
        .map_err(|_| MapLoadError::InvalidDimensions)?
        .checked_add(1)
        .ok_or(MapLoadError::InvalidDimensions)?;
    let vertex_count = vw.checked_mul(vh).ok_or(MapLoadError::InvalidDimensions)?;
    let mut underwater = vec![false; vertex_count];

    if !prepared_waters.is_empty() {
        for vy in 0..=geom.playable_height {
            let wy = i64::from(vy).saturating_mul(MAP_XY_FACTOR_I64);
            let vy_u = usize::try_from(vy).map_err(|_| MapLoadError::InvalidDimensions)?;
            let row = vy_u
                .checked_mul(vw)
                .ok_or(MapLoadError::InvalidDimensions)?;
            for vx in 0..=geom.playable_width {
                let wx = i64::from(vx).saturating_mul(MAP_XY_FACTOR_I64);
                let mut best_z: Option<i64> = None;
                for wp in &prepared_waters {
                    if wx >= wp.min_x
                        && wx <= wp.max_x
                        && wy >= wp.min_y
                        && wy <= wp.max_y
                        && point_in_water_polygon_no_aabb(wp.points, wx, wy)
                        && best_z.is_none_or(|z| wp.surface_z >= z)
                    {
                        best_z = Some(wp.surface_z);
                    }
                }
                if let Some(water_z) = best_z {
                    let h = sample_height(&map.heights, geom, vx, vy);
                    let terrain_scaled = i128::from(h).saturating_mul(MAP_HEIGHT_SCALE_NUM);
                    let water_scaled = i128::from(water_z).saturating_mul(MAP_HEIGHT_SCALE_DEN);
                    if terrain_scaled < water_scaled {
                        let vx_u =
                            usize::try_from(vx).map_err(|_| MapLoadError::InvalidDimensions)?;
                        if let Some(idx) = row.checked_add(vx_u)
                            && let Some(slot) = underwater.get_mut(idx)
                        {
                            *slot = true;
                        }
                    }
                }
            }
        }
    }

    let pw = usize::try_from(geom.playable_width).map_err(|_| MapLoadError::InvalidDimensions)?;
    let ph = usize::try_from(geom.playable_height).map_err(|_| MapLoadError::InvalidDimensions)?;
    let cell_count = pw.checked_mul(ph).ok_or(MapLoadError::InvalidDimensions)?;
    let mut terrain = Vec::with_capacity(cell_count);
    for py in 0..geom.playable_height {
        let py_u = usize::try_from(py).map_err(|_| MapLoadError::InvalidDimensions)?;
        let row0 = py_u
            .checked_mul(vw)
            .ok_or(MapLoadError::InvalidDimensions)?;
        let row1 = row0
            .checked_add(vw)
            .ok_or(MapLoadError::InvalidDimensions)?;
        for px in 0..geom.playable_width {
            let px_u = usize::try_from(px).map_err(|_| MapLoadError::InvalidDimensions)?;
            let is_water = underwater.get(row0 + px_u).copied().unwrap_or(false)
                || underwater.get(row0 + px_u + 1).copied().unwrap_or(false)
                || underwater.get(row1 + px_u).copied().unwrap_or(false)
                || underwater.get(row1 + px_u + 1).copied().unwrap_or(false);
            let cell_terrain = if is_water {
                PathTerrain::Water
            } else {
                let h00 = sample_height(&map.heights, geom, px, py);
                let h10 = sample_height(&map.heights, geom, px.saturating_add(1), py);
                let h01 = sample_height(&map.heights, geom, px, py.saturating_add(1));
                let h11 = sample_height(
                    &map.heights,
                    geom,
                    px.saturating_add(1),
                    py.saturating_add(1),
                );
                if is_cliff_cell_heights(h00, h10, h01, h11) {
                    PathTerrain::Cliff
                } else {
                    PathTerrain::Clear
                }
            };
            terrain.push(cell_terrain);
        }
    }

    PathGrid::new(geom.playable_width, geom.playable_height, terrain)
        .map_err(MapLoadError::PathGridFailed)
}

pub fn build_shroud_grid_from_map(
    map: &MapData,
    player_count: u32,
) -> Result<ShroudGrid, MapLoadError> {
    if player_count == 0 || player_count > MAX_SHROUD_PLAYERS {
        return Err(MapLoadError::InvalidPlayerCount);
    }
    let geom = validate_map_geometry(map)?;
    let (sw, sh) = shroud_dimensions_for_playable(geom.playable_width, geom.playable_height)?;
    ShroudGrid::new(sw, sh, player_count).map_err(MapLoadError::ShroudGridFailed)
}

#[cfg(test)]
mod tests {
    use lc_data::{LightSpecDef, MapCameraDef, MapLightSetDef, MapLightingDef, StringKey};

    use super::*;
    use crate::path_grid::PathCell;
    use crate::world::World;

    fn zero_light() -> LightSpecDef {
        LightSpecDef {
            ambient: ["0".to_string(), "0".to_string(), "0".to_string()],
            diffuse: ["0".to_string(), "0".to_string(), "0".to_string()],
            light_pos: ["0".to_string(), "0".to_string(), "0".to_string()],
        }
    }

    fn synthetic_map(
        playable_width: i64,
        playable_height: i64,
        border: i64,
        heights: Vec<u8>,
        water_polygons: Vec<WaterPolygonDef>,
    ) -> MapData {
        MapData {
            border,
            display_key: StringKey::new("MAP:Synthetic"),
            height: playable_height + 2 * border,
            height_scale: MAP_HEIGHT_SCALE_STR.to_string(),
            heights,
            id: "synthetic".to_string(),
            initial_camera: MapCameraDef {
                name: "InitialCameraPosition".to_string(),
                x: "0".to_string(),
                y: "0".to_string(),
                z: "0".to_string(),
            },
            is_campaign: false,
            is_multiplayer: false,
            is_shell_map: false,
            lighting: MapLightingDef {
                times_of_day: vec![MapLightSetDef {
                    object_1: zero_light(),
                    object_2: zero_light(),
                    object_main: zero_light(),
                    terrain_1: zero_light(),
                    terrain_2: zero_light(),
                    terrain_main: zero_light(),
                }],
            },
            name: "Synthetic".to_string(),
            num_players: 2,
            objects: Vec::new(),
            perimeter_triggers: Vec::new(),
            playable_height,
            playable_width,
            player_starts: Vec::new(),
            schema_version: 1,
            shadow_color: 0,
            supply_positions: Vec::new(),
            tech_positions: Vec::new(),
            terrain_classes: Vec::new(),
            tile_class_index: Vec::new(),
            time_of_day: 2,
            water_polygons,
            waypoints: Vec::new(),
            weather: "NORMAL".to_string(),
            width: playable_width + 2 * border,
            world_name: "Synthetic".to_string(),
            world_xy_factor: MAP_XY_FACTOR_STR.to_string(),
        }
    }

    fn water_poly(name: &str, points: Vec<[i64; 3]>, surface_z: &str) -> WaterPolygonDef {
        WaterPolygonDef {
            is_river: false,
            layer_name: String::new(),
            name: name.to_string(),
            points,
            river_start: 0,
            surface_z: surface_z.to_string(),
            trigger_id: 1,
        }
    }

    #[test]
    fn shroud_dimensions_ceiling_and_bounds() {
        assert_eq!(shroud_dimensions_for_playable(1, 1), Ok((1, 1)));
        assert_eq!(shroud_dimensions_for_playable(4, 4), Ok((1, 1)));
        assert_eq!(shroud_dimensions_for_playable(5, 4), Ok((2, 1)));
        assert_eq!(shroud_dimensions_for_playable(120, 120), Ok((30, 30)));
        assert_eq!(shroud_dimensions_for_playable(160, 160), Ok((40, 40)));
        assert_eq!(shroud_dimensions_for_playable(200, 200), Ok((50, 50)));
        assert_eq!(shroud_dimensions_for_playable(240, 240), Ok((60, 60)));
        assert_eq!(shroud_dimensions_for_playable(512, 512), Ok((128, 128)));
        assert_eq!(
            shroud_dimensions_for_playable(0, 160),
            Err(MapLoadError::InvalidDimensions)
        );
        assert_eq!(
            shroud_dimensions_for_playable(160, 0),
            Err(MapLoadError::InvalidDimensions)
        );
        assert_eq!(
            shroud_dimensions_for_playable(513, 160),
            Err(MapLoadError::InvalidDimensions)
        );
        assert_eq!(
            shroud_dimensions_for_playable(160, 513),
            Err(MapLoadError::InvalidDimensions)
        );
    }

    #[test]
    fn cliff_threshold_exact_boundary_and_water_override() -> Result<(), String> {
        assert!(!is_cliff_cell_heights(40, 40, 40, 55)); // delta = 15
        assert!(is_cliff_cell_heights(40, 40, 40, 56)); // delta = 16
        assert!(!is_cliff_cell_heights(55, 40, 40, 40));
        assert!(is_cliff_cell_heights(56, 40, 40, 40));

        // 3x1 playable map with border=1 (5x3 = 15 heights).
        // Cell (0,0): corners (1,1)=40,(2,1)=55,(1,2)=40,(2,2)=40 -> delta=15 (Clear).
        // Cell (1,0): corners (2,1)=55,(3,1)=39,(2,2)=40,(3,2)=40 -> delta=16 (Cliff).
        // Cell (2,0): corners (3,1)=39,(4,1)=20,(3,2)=40,(4,2)=40 -> delta=20, corner (4,1)=20 < 24 -> Water.
        let mut heights = vec![40_u8; 15];
        heights[5 + 2] = 55;
        heights[5 + 3] = 39;
        heights[5 + 4] = 20;
        let wp = water_poly(
            "RightWater",
            vec![[25, -10, 24], [50, -10, 24], [50, 30, 24], [25, 30, 24]],
            "24",
        );
        let map = synthetic_map(3, 1, 1, heights, vec![wp]);
        let grid = build_path_grid_from_map(&map).map_err(|e| e.to_string())?;
        assert_eq!(
            grid.terrain(PathCell { x: 0, y: 0 }),
            Some(PathTerrain::Clear)
        );
        assert_eq!(
            grid.terrain(PathCell { x: 1, y: 0 }),
            Some(PathTerrain::Cliff)
        );
        assert_eq!(
            grid.terrain(PathCell { x: 2, y: 0 }),
            Some(PathTerrain::Water)
        );
        Ok(())
    }

    #[test]
    fn point_in_water_polygon_rect_concave_slanted_and_extreme_i64() {
        let rect = [[0, 700, 24], [1600, 700, 24], [1600, 900, 24], [0, 900, 24]];
        assert!(!point_in_water_polygon(&rect, 0, 700));
        assert!(!point_in_water_polygon(&rect, 0, 800));
        assert!(!point_in_water_polygon(&rect, 10, 700));
        assert!(point_in_water_polygon(&rect, 10, 710));
        assert!(point_in_water_polygon(&rect, 1600, 900));
        assert!(!point_in_water_polygon(&rect, 1610, 800));

        let l_shape = [
            [0, 0, 0],
            [100, 0, 0],
            [100, 40, 0],
            [40, 40, 0],
            [40, 100, 0],
            [0, 100, 0],
        ];
        assert!(point_in_water_polygon(&l_shape, 20, 20));
        assert!(point_in_water_polygon(&l_shape, 80, 20));
        assert!(point_in_water_polygon(&l_shape, 20, 80));
        assert!(!point_in_water_polygon(&l_shape, 60, 60));
        assert!(!point_in_water_polygon(&l_shape, 80, 80));

        let tri = [[0, 0, 0], [100, 0, 0], [0, 100, 0]];
        assert!(point_in_water_polygon(&tri, 25, 25));
        assert!(point_in_water_polygon(&tri, 50, 50));
        assert!(!point_in_water_polygon(&tri, 51, 50));
        assert!(!point_in_water_polygon(&tri, 0, 100));

        let huge_tri = [
            [i64::MIN, i64::MIN, 0],
            [i64::MAX, i64::MIN, 0],
            [0, i64::MAX, 0],
        ];
        assert!(point_in_water_polygon(&huge_tri, 0, 0));
        assert!(!point_in_water_polygon(&huge_tri, i64::MAX, i64::MAX));
        assert!(!point_in_water_polygon(&[[0, 0, 0], [10, 10, 0]], 5, 5));

        let empty: [[i64; 3]; 0] = [];
        assert!(!point_in_water_polygon(&empty, 0, 0));
        let horizontal_collinear = [[0, 0, 0], [10, 0, 0], [20, 0, 0]];
        assert!(!point_in_water_polygon(&horizontal_collinear, 10, 0));
        let vertical_collinear = [[0, 0, 0], [0, 10, 0], [0, 20, 0]];
        assert!(!point_in_water_polygon(&vertical_collinear, 0, 5));
        assert!(!point_in_water_polygon(&vertical_collinear, 1, 5));
        let repeated_vertex = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
        assert!(!point_in_water_polygon(&repeated_vertex, 0, 0));
        assert!(!point_in_water_polygon(&repeated_vertex, 5, 5));

        // Directly exercise 256-bit signed product fallback beyond i128::MAX.
        assert_eq!(cmp_i128_product(i128::MAX, 2, i128::MAX, 3), Ordering::Less);
        assert_eq!(
            cmp_i128_product(i128::MAX, 3, i128::MAX, 2),
            Ordering::Greater
        );
        assert_eq!(
            cmp_i128_product(i128::MIN, i128::MIN, i128::MAX, i128::MAX),
            Ordering::Greater
        );
        assert_eq!(
            cmp_i128_product(i128::MIN, 2, i128::MIN, 3),
            Ordering::Greater
        );
        assert_eq!(
            cmp_i128_product(i128::MAX, 2, 0, i128::MAX),
            Ordering::Greater
        );
        assert_eq!(cmp_i128_product(i128::MIN, 2, 0, i128::MIN), Ordering::Less);
        assert_eq!(
            cmp_i128_product(i128::MIN, i128::MAX, i128::MAX, i128::MIN),
            Ordering::Equal
        );
    }

    #[test]
    fn build_path_grid_overlapping_water_polygons_and_negative_surface_z() -> Result<(), String> {
        let low = water_poly(
            "Low",
            vec![[-10, -10, 10], [40, -10, 10], [40, 40, 10], [-10, 40, 10]],
            "10",
        );
        let high = water_poly(
            "High",
            vec![[-10, -10, 24], [40, -10, 24], [40, 40, 24], [-10, 40, 24]],
            "24",
        );
        let heights = vec![30_u8; 16]; // 30 * 5 = 150; < 192 (z=24) but >= 80 (z=10).
        let map_a = synthetic_map(2, 2, 1, heights.clone(), vec![high.clone(), low.clone()]);
        let map_b = synthetic_map(2, 2, 1, heights, vec![low, high]);
        let grid_a = build_path_grid_from_map(&map_a).map_err(|e| e.to_string())?;
        let grid_b = build_path_grid_from_map(&map_b).map_err(|e| e.to_string())?;
        for y in 0..2 {
            for x in 0..2 {
                assert_eq!(grid_a.terrain(PathCell { x, y }), Some(PathTerrain::Water));
                assert_eq!(grid_b.terrain(PathCell { x, y }), Some(PathTerrain::Water));
            }
        }

        // Negative surface_z is accepted cleanly without a zero sentinel masking it.
        let neg = water_poly(
            "Negative",
            vec![
                [-10, -10, -10],
                [40, -10, -10],
                [40, 40, -10],
                [-10, 40, -10],
            ],
            "-10",
        );
        let neg_map = synthetic_map(2, 2, 1, vec![0_u8; 16], vec![neg]);
        let neg_grid = build_path_grid_from_map(&neg_map).map_err(|e| e.to_string())?;
        for y in 0..2 {
            for x in 0..2 {
                assert_eq!(
                    neg_grid.terrain(PathCell { x, y }),
                    Some(PathTerrain::Clear)
                );
            }
        }
        Ok(())
    }

    #[test]
    fn build_path_grid_zero_border_edge_clamping_and_zones() -> Result<(), String> {
        // 4x4 playable map with border=0; only vertex (3,3) raised by 16 -> cells (2,2), (3,2), (2,3) are Cliff.
        // Cell (3,3) clamps all 4 corners to (3,3)=26 (delta=0 -> Clear), isolated in zone 2.
        let mut heights = vec![10_u8; 16];
        heights[3 * 4 + 3] = 26;
        let map = synthetic_map(4, 4, 0, heights, Vec::new());
        let grid = build_path_grid_from_map(&map).map_err(|e| e.to_string())?;
        assert!(!grid.zones_dirty());
        assert_eq!(grid.zone_count(), Some(2));
        assert_eq!(
            grid.terrain(PathCell { x: 2, y: 2 }),
            Some(PathTerrain::Cliff)
        );
        assert_eq!(
            grid.terrain(PathCell { x: 3, y: 2 }),
            Some(PathTerrain::Cliff)
        );
        assert_eq!(
            grid.terrain(PathCell { x: 2, y: 3 }),
            Some(PathTerrain::Cliff)
        );
        assert_eq!(
            grid.terrain(PathCell { x: 3, y: 3 }),
            Some(PathTerrain::Clear)
        );
        assert_eq!(grid.zone_of(PathCell { x: 0, y: 0 }), Some(1));
        assert_eq!(grid.zone_of(PathCell { x: 3, y: 3 }), Some(2));
        Ok(())
    }

    #[test]
    fn map_load_validation_rejects_malformed_inputs() -> Result<(), String> {
        let valid = synthetic_map(4, 4, 1, vec![40_u8; 36], Vec::new());
        assert!(build_path_grid_from_map(&valid).is_ok());
        assert!(build_shroud_grid_from_map(&valid, 2).is_ok());
        assert!(World::from_map(1, 2, 100, &valid).is_ok());

        let mut bad_dim_zero = valid.clone();
        bad_dim_zero.playable_width = 0;
        assert_eq!(
            build_path_grid_from_map(&bad_dim_zero),
            Err(MapLoadError::InvalidDimensions)
        );

        let mut bad_dim_big = valid.clone();
        bad_dim_big.playable_width = i64::from(MAX_PATH_GRID_DIMENSION) + 1;
        bad_dim_big.width = bad_dim_big.playable_width + 2;
        assert_eq!(
            build_path_grid_from_map(&bad_dim_big),
            Err(MapLoadError::InvalidDimensions)
        );

        let mut bad_dim_mismatch = valid.clone();
        bad_dim_mismatch.width = 7;
        assert_eq!(
            build_path_grid_from_map(&bad_dim_mismatch),
            Err(MapLoadError::InvalidDimensions)
        );

        let mut bad_heights = valid.clone();
        bad_heights.heights.pop();
        assert_eq!(
            build_path_grid_from_map(&bad_heights),
            Err(MapLoadError::InvalidHeightsLength)
        );
        let mut empty_heights = valid.clone();
        empty_heights.heights.clear();
        assert_eq!(
            build_path_grid_from_map(&empty_heights),
            Err(MapLoadError::InvalidHeightsLength)
        );

        let mut bad_xy_scale = valid.clone();
        bad_xy_scale.world_xy_factor = "20".to_string();
        assert_eq!(
            build_path_grid_from_map(&bad_xy_scale),
            Err(MapLoadError::UnsupportedScale)
        );

        let mut bad_h_scale = valid.clone();
        bad_h_scale.height_scale = "0.5".to_string();
        assert_eq!(
            build_shroud_grid_from_map(&bad_h_scale, 2),
            Err(MapLoadError::UnsupportedScale)
        );

        let bad_polys = [
            water_poly("TooFew", vec![[0, 0, 24], [10, 0, 24]], "24"),
            water_poly(
                "PlusSign",
                vec![[0, 0, 24], [10, 0, 24], [10, 10, 24]],
                "+24",
            ),
            water_poly(
                "LeadingZero",
                vec![[0, 0, 24], [10, 0, 24], [10, 10, 24]],
                "024",
            ),
            water_poly(
                "NegativeZero",
                vec![[0, 0, 0], [10, 0, 0], [10, 10, 0]],
                "-0",
            ),
            water_poly(
                "OverflowHigh",
                vec![[0, 0, 24], [10, 0, 24], [10, 10, 24]],
                "9223372036854775808",
            ),
            water_poly(
                "OverflowLow",
                vec![[0, 0, 0], [10, 0, 0], [10, 10, 0]],
                "-9223372036854775809",
            ),
            water_poly("WrongZ", vec![[0, 0, 24], [10, 0, 24], [10, 10, 24]], "20"),
            water_poly(
                "HugeCoord",
                vec![[0, 0, 0], [MAX_MAP_WATER_COORD_ABS + 1, 0, 0], [0, 10, 0]],
                "0",
            ),
            water_poly(
                "HugeNegCoord",
                vec![
                    [0, 0, 0],
                    [-(MAX_MAP_WATER_COORD_ABS + 1), 0, 0],
                    [0, 10, 0],
                ],
                "0",
            ),
        ];
        for wp in bad_polys {
            let mut m = valid.clone();
            m.water_polygons = vec![wp];
            assert_eq!(
                build_path_grid_from_map(&m),
                Err(MapLoadError::InvalidWaterPolygon)
            );
        }

        let mut max_polys = valid.clone();
        max_polys.water_polygons =
            vec![
                water_poly("P", vec![[0, 0, 0], [10, 0, 0], [0, 10, 0]], "0");
                MAX_MAP_WATER_POLYGONS
            ];
        assert!(build_path_grid_from_map(&max_polys).is_ok());
        let mut too_many = valid.clone();
        too_many.water_polygons = vec![
            water_poly("P", vec![[0, 0, 0], [10, 0, 0], [0, 10, 0]], "0");
            MAX_MAP_WATER_POLYGONS + 1
        ];
        assert_eq!(
            build_path_grid_from_map(&too_many),
            Err(MapLoadError::TooManyWaterPolygons)
        );

        let max_points_poly = water_poly(
            "MaxPoints",
            vec![[0, 0, 0]; MAX_MAP_WATER_POLYGON_POINTS],
            "0",
        );
        let mut max_points_map = valid.clone();
        max_points_map.water_polygons = vec![max_points_poly.clone()];
        assert!(build_path_grid_from_map(&max_points_map).is_ok());
        let mut too_many_points = max_points_poly;
        too_many_points.points.push([0, 0, 0]);
        let mut too_many_points_map = valid.clone();
        too_many_points_map.water_polygons = vec![too_many_points];
        assert_eq!(
            build_path_grid_from_map(&too_many_points_map),
            Err(MapLoadError::InvalidWaterPolygon)
        );

        assert!(build_shroud_grid_from_map(&valid, MAX_SHROUD_PLAYERS).is_ok());
        assert_eq!(
            build_shroud_grid_from_map(&valid, 0),
            Err(MapLoadError::InvalidPlayerCount)
        );
        assert_eq!(
            build_shroud_grid_from_map(&valid, MAX_SHROUD_PLAYERS + 1),
            Err(MapLoadError::InvalidPlayerCount)
        );
        assert!(matches!(
            World::from_map(1, 0, 100, &valid),
            Err(MapLoadError::InvalidPlayerCount)
        ));
        assert!(matches!(
            World::from_map(1, MAX_SHROUD_PLAYERS + 1, 100, &valid),
            Err(MapLoadError::InvalidPlayerCount)
        ));
        Ok(())
    }
}
