// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-O`: map-derived `PathGrid`, `ShroudGrid`, and `World::from_map`.

use lc_data::MapData;
use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, DamageableState, EntityArena, EntityColumns, EntityTransform, MAX_EXPANSIONS_PER_TICK,
    MAX_SHROUD_PLAYERS, MapLoadError, PartitionGrid, PathCell, PathOutcome, PathRequest,
    PathTerrain, Pathfinder, SNAPSHOT_FORMAT_VERSION, ShroudCell, ShroudStatus, VisionColumns,
    VisionConfig, VisionState, World, WorldSnapshot, build_path_grid_from_map,
    build_shroud_grid_from_map, shroud_cell_of,
};

struct MapFixtureExpectation {
    id: &'static str,
    json: &'static str,
    playable_w: u32,
    playable_h: u32,
    shroud_w: u32,
    shroud_h: u32,
    clear: usize,
    water: usize,
    cliff: usize,
}

const ALL_MAP_FIXTURES: [MapFixtureExpectation; 9] = [
    MapFixtureExpectation {
        id: "campaign_china",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/campaign_china.data"),
        playable_w: 160,
        playable_h: 160,
        shroud_w: 40,
        shroud_h: 40,
        clear: 23_686,
        water: 1_914,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "emerald_crossing",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/emerald_crossing.data"),
        playable_w: 160,
        playable_h: 160,
        shroud_w: 40,
        shroud_h: 40,
        clear: 23_686,
        water: 1_914,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "campaign_usa",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/campaign_usa.data"),
        playable_w: 160,
        playable_h: 160,
        shroud_w: 40,
        shroud_h: 40,
        clear: 25_600,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "dustbowl_valley",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data"),
        playable_w: 160,
        playable_h: 160,
        shroud_w: 40,
        shroud_h: 40,
        clear: 25_600,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "frostline_ridge",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/frostline_ridge.data"),
        playable_w: 200,
        playable_h: 200,
        shroud_w: 50,
        shroud_h: 50,
        clear: 40_000,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "iron_metropolis",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/iron_metropolis.data"),
        playable_w: 200,
        playable_h: 200,
        shroud_w: 50,
        shroud_h: 50,
        clear: 40_000,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "campaign_gla",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/campaign_gla.data"),
        playable_w: 240,
        playable_h: 240,
        shroud_w: 60,
        shroud_h: 60,
        clear: 57_600,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "six_peaks_basin",
        json: include_str!("../../lc-data/tests/fixtures/data/maps/six_peaks_basin.data"),
        playable_w: 240,
        playable_h: 240,
        shroud_w: 60,
        shroud_h: 60,
        clear: 57_600,
        water: 0,
        cliff: 0,
    },
    MapFixtureExpectation {
        id: "shellmapliberatedcommander",
        json: include_str!(
            "../../lc-data/tests/fixtures/data/maps/shellmapliberatedcommander.data"
        ),
        playable_w: 120,
        playable_h: 120,
        shroud_w: 30,
        shroud_h: 30,
        clear: 14_400,
        water: 0,
        cliff: 0,
    },
];

fn load_emerald_crossing() -> Result<MapData, String> {
    serde_json::from_str::<MapData>(include_str!(
        "../../lc-data/tests/fixtures/data/maps/emerald_crossing.data"
    ))
    .map_err(|e| format!("parse emerald_crossing.data: {e}"))
}

#[test]
fn p2o_all_nine_map_fixtures_exact_path_and_shroud_counts() -> Result<(), String> {
    for fx in &ALL_MAP_FIXTURES {
        let map: MapData =
            serde_json::from_str(fx.json).map_err(|e| format!("parse {}: {e}", fx.id))?;
        let grid = build_path_grid_from_map(&map).map_err(|e| format!("{}: {e}", fx.id))?;
        let shroud = build_shroud_grid_from_map(&map, 2).map_err(|e| format!("{}: {e}", fx.id))?;

        assert_eq!(grid.width(), fx.playable_w, "{} width", fx.id);
        assert_eq!(grid.height(), fx.playable_h, "{} height", fx.id);
        assert!(!grid.zones_dirty(), "{} zones_dirty", fx.id);
        assert_eq!(grid.zone_count(), Some(1), "{} zone_count", fx.id);

        assert_eq!(shroud.width(), fx.shroud_w, "{} shroud width", fx.id);
        assert_eq!(shroud.height(), fx.shroud_h, "{} shroud height", fx.id);
        assert_eq!(shroud.player_count(), 2, "{} shroud players", fx.id);

        let mut clear = 0_usize;
        let mut water = 0_usize;
        let mut cliff = 0_usize;
        for y in 0..fx.playable_h {
            let Ok(yi) = i32::try_from(y) else {
                return Err(format!("{} y overflow", fx.id));
            };
            for x in 0..fx.playable_w {
                let Ok(xi) = i32::try_from(x) else {
                    return Err(format!("{} x overflow", fx.id));
                };
                match grid.terrain(PathCell { x: xi, y: yi }) {
                    Some(PathTerrain::Clear) => clear += 1,
                    Some(PathTerrain::Water) => water += 1,
                    Some(PathTerrain::Cliff) => cliff += 1,
                    other => return Err(format!("{} unexpected terrain {other:?}", fx.id)),
                }
            }
        }
        assert_eq!(clear, fx.clear, "{} clear count", fx.id);
        assert_eq!(water, fx.water, "{} water count", fx.id);
        assert_eq!(cliff, fx.cliff, "{} cliff count", fx.id);
    }
    Ok(())
}

#[test]
fn p2o_emerald_crossing_player_starts_and_river_ford_pathfinding() -> Result<(), String> {
    let map = load_emerald_crossing()?;
    let mut grid = build_path_grid_from_map(&map).map_err(|e| e.to_string())?;

    let start = PathCell { x: 32, y: 32 };
    let goal = PathCell { x: 128, y: 128 };
    assert_eq!(grid.terrain(start), Some(PathTerrain::Clear));
    assert_eq!(grid.terrain(goal), Some(PathTerrain::Clear));
    assert_eq!(grid.zone_of(start), Some(1));
    assert_eq!(grid.zone_of(goal), Some(1));

    let mut river_water_in_band = 0_usize;
    let mut river_water_outside_band = 0_usize;
    let mut row_80_water = 0_usize;
    for y in 0..160_i32 {
        for x in 0..160_i32 {
            if grid.terrain(PathCell { x, y }) == Some(PathTerrain::Water) {
                if (70..=90).contains(&y) {
                    river_water_in_band += 1;
                    if y == 80 {
                        row_80_water += 1;
                    }
                } else {
                    river_water_outside_band += 1;
                }
            }
        }
    }
    assert_eq!(river_water_in_band, 1_914);
    assert_eq!(river_water_outside_band, 0);
    assert!(row_80_water > 0);

    let mut pf = Pathfinder::new();
    let unit_id = lc_sim::EntityId::new(0, 1);
    pf.enqueue(
        &grid,
        PathRequest {
            unit_id,
            start,
            goal,
        },
    )
    .map_err(|e| e.to_string())?;
    for _ in 0..20 {
        let _ = pf
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        if pf.result(unit_id).is_some() {
            break;
        }
    }
    let result = pf
        .result(unit_id)
        .ok_or_else(|| "pathfinder did not complete route".to_string())?;
    assert_eq!(result.outcome, PathOutcome::Found);
    assert_eq!(result.path.first(), Some(&start));
    assert_eq!(result.path.last(), Some(&goal));
    for &c in &result.path {
        assert_eq!(grid.terrain(c), Some(PathTerrain::Clear));
    }
    for pair in result.path.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        if a.x != b.x && a.y != b.y {
            assert_eq!(
                grid.terrain(PathCell { x: b.x, y: a.y }),
                Some(PathTerrain::Clear)
            );
            assert_eq!(
                grid.terrain(PathCell { x: a.x, y: b.y }),
                Some(PathTerrain::Clear)
            );
        }
    }
    Ok(())
}

#[test]
fn p2o_world_from_map_snapshot_json_roundtrip_and_twin_continuation() -> Result<(), String> {
    let map = load_emerald_crossing()?;
    assert!(matches!(
        World::from_map(2026, 0, 500, &map),
        Err(MapLoadError::InvalidPlayerCount)
    ));
    assert!(matches!(
        World::from_map(2026, MAX_SHROUD_PLAYERS + 1, 500, &map),
        Err(MapLoadError::InvalidPlayerCount)
    ));

    let mut original = World::from_map(2026, 2, 500, &map).map_err(|e| e.to_string())?;
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(original.path_grid().width(), 160);
    assert_eq!(original.path_grid().height(), 160);
    assert!(!original.path_grid().zones_dirty());
    assert_eq!(original.path_grid().zone_count(), Some(1));
    assert_eq!(original.shroud().width(), 40);
    assert_eq!(original.shroud().height(), 40);
    assert_eq!(original.shroud().player_count(), 2);

    let snap = original.to_snapshot();
    assert_eq!(snap.format_version, 12);
    let direct = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(original.hash_state(), direct.hash_state());

    let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
    let decoded: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&decoded).map_err(|e| e.to_string())?;
    assert_eq!(original.hash_state(), restored.hash_state());

    for _ in 0..30 {
        original.step_tick();
        restored.step_tick();
        assert_eq!(original.hash_state(), restored.hash_state());
    }
    Ok(())
}

#[test]
fn p2o_world_from_map_shroud_reveal_and_pathfind_integration() -> Result<(), String> {
    let map = load_emerald_crossing()?;
    let base_world = World::from_map(77, 2, 1_000, &map).map_err(|e| e.to_string())?;
    let start_pos = FixedVec2::new(Fixed::from_int(320), Fixed::from_int(320));
    let start_shroud = ShroudCell { x: 8, y: 8 };
    assert_eq!(shroud_cell_of(start_pos), start_shroud);
    assert_eq!(
        base_world.shroud().cell_status(0, start_shroud),
        ShroudStatus::Shrouded
    );
    assert_eq!(
        base_world.shroud().cell_status(1, start_shroud),
        ShroudStatus::Shrouded
    );

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let mut vision = VisionColumns::new();
    let health = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id0 = components
        .spawn(
            &mut arena,
            EntityTransform::new(start_pos, Fixed::ZERO, Angle::ZERO),
            0,
            1,
            health,
        )
        .map_err(|e| e.to_string())?;
    partition
        .insert(id0, start_pos)
        .map_err(|e| e.to_string())?;
    vision
        .attach(
            &arena,
            id0,
            VisionState::new(VisionConfig::default_unit()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let start_cell = PathCell { x: 32, y: 32 };
    let goal_cell = PathCell { x: 128, y: 128 };
    let mut pf = Pathfinder::new();
    pf.enqueue(
        base_world.path_grid(),
        PathRequest {
            unit_id: id0,
            start: start_cell,
            goal: goal_cell,
        },
    )
    .map_err(|e| e.to_string())?;

    let mut snap = base_world.to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions.slots = vec![None];
    snap.physics.slots = vec![None];
    snap.weapons.slots = vec![None];
    snap.turrets.slots = vec![None];
    snap.brains.slots = vec![None];
    snap.lifecycles.slots = vec![None];
    snap.vision = vision.to_snapshot(&arena);
    snap.partition = partition.to_snapshot();
    snap.pathfinder = pf.to_snapshot();

    let mut twin_a = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
    let decoded: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut twin_b = World::from_snapshot(&decoded).map_err(|e| e.to_string())?;
    assert_eq!(twin_a.hash_state(), twin_b.hash_state());

    twin_a.step_ticks(5);
    twin_b.step_ticks(5);
    assert_eq!(twin_a.hash_state(), twin_b.hash_state());

    assert_eq!(
        twin_a.shroud().cell_status(0, start_shroud),
        ShroudStatus::Clear
    );
    assert_eq!(
        twin_a.shroud().cell_status(1, start_shroud),
        ShroudStatus::Shrouded
    );

    let res = twin_a
        .pathfinder()
        .result(id0)
        .ok_or_else(|| "world pathfinder did not complete route".to_string())?;
    assert_eq!(res.outcome, PathOutcome::Found);
    assert_eq!(res.path.first(), Some(&start_cell));
    assert_eq!(res.path.last(), Some(&goal_cell));
    for &c in &res.path {
        assert_eq!(twin_a.path_grid().terrain(c), Some(PathTerrain::Clear));
    }

    let post_snap = twin_a.to_snapshot();
    let post_restored = World::from_snapshot(&post_snap).map_err(|e| e.to_string())?;
    assert_eq!(twin_a.hash_state(), post_restored.hash_state());
    Ok(())
}
