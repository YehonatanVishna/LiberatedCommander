# SPDX-License-Identifier: GPL-3.0-or-later
extends SceneTree

var _failed: bool = false
var _step: int = 0
var _frame: int = 0
var _main: Node = null
var _sim: Node = null
var _map_view: Node = null
var _catalog: Node = null
var _unloaded: Node = null
var _post_load_hash: String = ""

func _initialize() -> void:
    var packed = load("res://scenes/Main.tscn")
    _main = packed.instantiate()
    root.add_child(_main)
    _sim = _main.get_node_or_null("SimRoot")
    _map_view = _main.get_node_or_null("MapView")
    if _main == null or _sim == null or _map_view == null:
        _fail("missing Main/SimRoot/MapView")
        return
    if not _main.get_node_or_null("StatusLabel"):
        _fail("missing StatusLabel")
        return
    if not _main.get_node_or_null("CameraRig"):
        _fail("missing CameraRig")
        return

    var map_view_methods = [
        "load_map_from_catalog", "has_map", "get_last_error", "get_map_width",
        "get_map_height", "get_map_border", "get_bounds_width_world",
        "get_bounds_height_world", "height_at_world", "get_chunk_count",
        "get_total_vertex_count", "get_total_triangle_count",
        "get_water_polygon_count", "get_water_vertex_count", "get_water_triangle_count",
    ]
    for method_name in map_view_methods:
        if not _map_view.has_method(method_name):
            _fail("MapView missing method " + method_name)
            return

    var sim_methods = [
        "load_map_from_catalog", "get_last_error", "get_alive_entity_count",
        "get_tick", "get_state_hash_hex", "set_paused",
    ]
    for method_name in sim_methods:
        if not _sim.has_method(method_name):
            _fail("SimRoot missing method " + method_name)
            return

    _catalog = ClassDB.instantiate("DataCatalog")
    root.add_child(_catalog)
    if not _catalog.load_data("res://data"):
        _fail("catalog load_data failed")
        return
    _unloaded = ClassDB.instantiate("DataCatalog")
    root.add_child(_unloaded)

    _step = 1

func _process(delta: float) -> bool:
    if _failed:
        return true
    if _step == 1:
        # Unloaded state.
        if not _check(_map_view.has_map() == false, "initial has_map"): return true
        if not _check(int(_map_view.get_map_width()) == 0, "initial width"): return true
        if not _check(int(_map_view.get_map_height()) == 0, "initial height"): return true
        if not _check(int(_map_view.get_map_border()) == 0, "initial border"): return true
        if not _check(absf(_map_view.get_bounds_width_world() - 0.0) <= 0.001, "initial bounds w"): return true
        if not _check(absf(_map_view.get_bounds_height_world() - 0.0) <= 0.001, "initial bounds h"): return true
        if not _check(absf(_map_view.height_at_world(10.0, 20.0) - 0.0) <= 0.01, "initial height sample"): return true
        if not _check(str(_map_view.get_last_error()) == "", "initial last_error"): return true
        var meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 0, "initial mesh children"): return true

        # Unloaded catalog.
        if not _check(_map_view.load_map_from_catalog(_unloaded, "dustbowl_valley") == false, "unloaded load"): return true
        if not _check(str(_map_view.get_last_error()) != "", "unloaded error"): return true
        if not _check(_map_view.has_map() == false, "unloaded has_map"): return true
        meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 0, "unloaded mesh children"): return true

        # Missing map.
        if not _check(_map_view.load_map_from_catalog(_catalog, "missing_map") == false, "missing map load"): return true
        if not _check(str(_map_view.get_last_error()) != "", "missing map error"): return true
        if not _check(_map_view.has_map() == false, "missing map has_map"): return true

        # Load dustbowl.
        if not _check(_map_view.load_map_from_catalog(_catalog, "dustbowl_valley") == true, "dustbowl load"): return true
        if not _check(str(_map_view.get_last_error()) == "", "dustbowl error"): return true
        if not _check(_map_view.has_map() == true, "dustbowl has_map"): return true
        if not _check(int(_map_view.get_map_width()) == 180, "dustbowl width"): return true
        if not _check(int(_map_view.get_map_height()) == 180, "dustbowl height"): return true
        if not _check(int(_map_view.get_map_border()) == 10, "dustbowl border"): return true
        if not _check(absf(_map_view.get_bounds_width_world() - 1600.0) <= 0.001, "dustbowl bounds w"): return true
        if not _check(absf(_map_view.get_bounds_height_world() - 1600.0) <= 0.001, "dustbowl bounds h"): return true
        if not _check(int(_map_view.get_chunk_count()) == 36, "dustbowl chunks"): return true
        if not _check(int(_map_view.get_total_vertex_count()) == 34225, "dustbowl vertices"): return true
        if not _check(int(_map_view.get_total_triangle_count()) == 64082, "dustbowl triangles"): return true
        if not _check(int(_map_view.get_water_polygon_count()) == 0, "dustbowl water polys"): return true
        if not _check(int(_map_view.get_water_vertex_count()) == 0, "dustbowl water verts"): return true
        if not _check(int(_map_view.get_water_triangle_count()) == 0, "dustbowl water tris"): return true

        if not _check(absf(_map_view.height_at_world(0.0, 0.0) - 52.5) <= 1e-9, "height 0,0"): return true
        if not _check(absf(_map_view.height_at_world(5.0, 5.0) - 52.03125) <= 1e-9, "height 5,5"): return true
        if not _check(absf(_map_view.height_at_world(800.0, 800.0) - 30.0) <= 1e-9, "height 800,800"): return true
        if not _check(absf(_map_view.height_at_world(-500.0, -500.0) - 69.375) <= 1e-9, "height -500"): return true
        if not _check(absf(_map_view.height_at_world(5000.0, 5000.0) - 67.5) <= 1e-9, "height 5000"): return true

        var terrain_node = _map_view.get_node_or_null("TerrainMesh")
        var water_node = _map_view.get_node_or_null("WaterMesh")
        if not _check(terrain_node != null and terrain_node is MeshInstance3D, "terrain node"): return true
        if not _check(water_node != null and water_node is MeshInstance3D, "water node"): return true
        meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 2, "dustbowl mesh children"): return true

        var terrain_mesh = terrain_node.mesh
        if not _check(terrain_mesh is ArrayMesh, "terrain mesh type"): return true
        if not _check(terrain_mesh.get_surface_count() == 36, "terrain surfaces"): return true
        if not _check(terrain_mesh.surface_get_array_len(0) == 1089, "terrain surf0 len"): return true
        if not _check(terrain_mesh.surface_get_array_index_len(0) == 6144, "terrain surf0 idx"): return true
        if not _check(terrain_mesh.surface_get_array_len(35) == 400, "terrain surf35 len"): return true
        if not _check(terrain_mesh.surface_get_array_index_len(35) == 2166, "terrain surf35 idx"): return true
        var aabb = terrain_mesh.get_aabb()
        if not _check(aabb.size.x >= 1789.9, "terrain aabb x"): return true
        if not _check(aabb.size.z >= 1789.9, "terrain aabb z"): return true

        var water_mesh = water_node.mesh
        if not _check(water_mesh is ArrayMesh, "water mesh type"): return true
        if not _check(water_mesh.get_surface_count() == 0, "water surfaces 0"): return true

        var arrays = terrain_mesh.surface_get_arrays(14)
        var verts = arrays[Mesh.ARRAY_VERTEX]
        var normals = arrays[Mesh.ARRAY_NORMAL]
        var uvs = arrays[Mesh.ARRAY_TEX_UV]
        var idx = arrays[Mesh.ARRAY_INDEX]
        if not _check(verts.size() == 1089, "verts size"): return true
        if not _check(normals.size() == 1089, "normals size"): return true
        if not _check(uvs.size() == 1089, "uvs size"): return true
        if not _check(idx.size() == 6144, "idx size"): return true
        if not _check(absf(verts[884].x - 800.0) <= 0.01 and absf(verts[884].y - 30.0) <= 0.01 and absf(verts[884].z + 800.0) <= 0.01, "verts 884"): return true
        if not _check(absf(normals[884].x - 0.0) <= 0.001 and absf(normals[884].y - 1.0) <= 0.001 and absf(normals[884].z - 0.0) <= 0.001, "normal 884"): return true
        if not _check(absf(uvs[884].x - 20.0) <= 0.001 and absf(uvs[884].y - 20.0) <= 0.001, "uv 884"): return true
        if not _check(int(idx[0]) == 0 and int(idx[1]) == 1 and int(idx[2]) == 33 and int(idx[3]) == 1 and int(idx[4]) == 34 and int(idx[5]) == 33, "idx first6"): return true

        var arrays0 = terrain_mesh.surface_get_arrays(0)
        var v0 = arrays0[Mesh.ARRAY_VERTEX]
        var n0 = arrays0[Mesh.ARRAY_NORMAL]
        var uv0 = arrays0[Mesh.ARRAY_TEX_UV]
        if not _check(absf(v0[0].x + 100.0) <= 0.01 and absf(v0[0].y - 69.375) <= 0.01 and absf(v0[0].z - 100.0) <= 0.01, "v0"): return true
        if not _check(absf(v0[340].x - 0.0) <= 0.01 and absf(v0[340].y - 52.5) <= 0.01 and absf(v0[340].z - 0.0) <= 0.01, "v340"): return true
        if not _check(absf(n0[340].x - 0.09293673162131846) <= 0.001 and absf(n0[340].y - 0.9913251372940636) <= 0.001 and absf(n0[340].z + 0.09293673162131846) <= 0.001, "n340"): return true
        if not _check(absf(uv0[0].x + 2.5) <= 0.001 and absf(uv0[0].y + 2.5) <= 0.001, "uv0"): return true

        var arrays35 = terrain_mesh.surface_get_arrays(35)
        var v35 = arrays35[Mesh.ARRAY_VERTEX]
        var uv35 = arrays35[Mesh.ARRAY_TEX_UV]
        if not _check(absf(v35[399].x - 1690.0) <= 0.01 and absf(v35[399].y - 67.5) <= 0.01 and absf(v35[399].z + 1690.0) <= 0.01, "v35"): return true
        if not _check(absf(uv35[399].x - 42.25) <= 0.001 and absf(uv35[399].y - 42.25) <= 0.001, "uv35"): return true

        # Reload emerald.
        if not _check(_map_view.load_map_from_catalog(_catalog, "emerald_crossing") == true, "emerald load"): return true
        if not _check(str(_map_view.get_last_error()) == "", "emerald error"): return true
        if not _check(int(_map_view.get_map_width()) == 180, "emerald width"): return true
        if not _check(int(_map_view.get_map_height()) == 180, "emerald height"): return true
        if not _check(int(_map_view.get_map_border()) == 10, "emerald border"): return true
        if not _check(absf(_map_view.get_bounds_width_world() - 1600.0) <= 0.001, "emerald bounds w"): return true
        if not _check(absf(_map_view.get_bounds_height_world() - 1600.0) <= 0.001, "emerald bounds h"): return true
        if not _check(int(_map_view.get_chunk_count()) == 36, "emerald chunks"): return true
        if not _check(int(_map_view.get_total_vertex_count()) == 34225, "emerald verts"): return true
        if not _check(int(_map_view.get_total_triangle_count()) == 64082, "emerald tris"): return true
        if not _check(int(_map_view.get_water_polygon_count()) == 1, "emerald water polys"): return true
        if not _check(int(_map_view.get_water_vertex_count()) == 4, "emerald water verts"): return true
        if not _check(int(_map_view.get_water_triangle_count()) == 2, "emerald water tris"): return true
        meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 2, "emerald mesh children"): return true

        water_node = _map_view.get_node_or_null("WaterMesh")
        water_mesh = water_node.mesh
        if not _check(water_mesh is ArrayMesh, "water mesh type"): return true
        if not _check(water_mesh.get_surface_count() == 1, "water surfaces"): return true
        if not _check(water_mesh.surface_get_array_len(0) == 4, "water vert len"): return true
        if not _check(water_mesh.surface_get_array_index_len(0) == 6, "water idx len"): return true
        var warrays = water_mesh.surface_get_arrays(0)
        var wverts = warrays[Mesh.ARRAY_VERTEX]
        var wnorms = warrays[Mesh.ARRAY_NORMAL]
        var wuvs = warrays[Mesh.ARRAY_TEX_UV]
        var widx = warrays[Mesh.ARRAY_INDEX]
        if not _check(absf(wverts[0].x - 0.0) <= 0.01 and absf(wverts[0].y - 24.0) <= 0.01 and absf(wverts[0].z + 700.0) <= 0.01, "wv0"): return true
        if not _check(absf(wverts[1].x - 1600.0) <= 0.01 and absf(wverts[1].y - 24.0) <= 0.01 and absf(wverts[1].z + 700.0) <= 0.01, "wv1"): return true
        if not _check(absf(wverts[2].x - 1600.0) <= 0.01 and absf(wverts[2].y - 24.0) <= 0.01 and absf(wverts[2].z + 900.0) <= 0.01, "wv2"): return true
        if not _check(absf(wverts[3].x - 0.0) <= 0.01 and absf(wverts[3].y - 24.0) <= 0.01 and absf(wverts[3].z + 900.0) <= 0.01, "wv3"): return true
        for vi in range(4):
            if not _check(absf(wnorms[vi].x - 0.0) <= 0.001 and absf(wnorms[vi].y - 1.0) <= 0.001 and absf(wnorms[vi].z - 0.0) <= 0.001, "wnorm"): return true
        if not _check(absf(wuvs[0].x - 0.0) <= 0.001 and absf(wuvs[0].y - 17.5) <= 0.001, "wuv0"): return true
        if not _check(absf(wuvs[1].x - 40.0) <= 0.001 and absf(wuvs[1].y - 17.5) <= 0.001, "wuv1"): return true
        if not _check(absf(wuvs[2].x - 40.0) <= 0.001 and absf(wuvs[2].y - 22.5) <= 0.001, "wuv2"): return true
        if not _check(absf(wuvs[3].x - 0.0) <= 0.001 and absf(wuvs[3].y - 22.5) <= 0.001, "wuv3"): return true
        for ti in range(0, 6, 3):
            var a = int(widx[ti])
            var b = int(widx[ti + 1])
            var c = int(widx[ti + 2])
            var va = wverts[a]
            var vb = wverts[b]
            var vc = wverts[c]
            var cross_y = (vb.x - va.x) * (vc.z - va.z) - (vb.z - va.z) * (vc.x - va.x)
            if not _check(cross_y < 0.0, "water cross Y"): return true

        # Reload dustbowl.
        if not _check(_map_view.load_map_from_catalog(_catalog, "dustbowl_valley") == true, "reload dustbowl"): return true
        if not _check(str(_map_view.get_last_error()) == "", "reload dustbowl error"): return true
        if not _check(_map_view.has_map() == true, "reload dustbowl has_map"): return true
        if not _check(int(_map_view.get_map_width()) == 180, "reload dustbowl width"): return true
        if not _check(int(_map_view.get_chunk_count()) == 36, "reload dustbowl chunks"): return true
        if not _check(int(_map_view.get_water_polygon_count()) == 0, "reload dustbowl water"): return true
        water_node = _map_view.get_node_or_null("WaterMesh")
        water_mesh = water_node.mesh
        if not _check(water_mesh.get_surface_count() == 0, "reload water surfaces"): return true
        meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 2, "reload mesh children"): return true

        # Failed load leaves previous state.
        if not _check(_map_view.load_map_from_catalog(_catalog, "missing_map") == false, "failed missing load"): return true
        if not _check(str(_map_view.get_last_error()) != "", "failed missing error"): return true
        if not _check(_map_view.has_map() == true, "failed missing has_map"): return true
        if not _check(int(_map_view.get_map_width()) == 180, "failed missing width"): return true
        if not _check(int(_map_view.get_chunk_count()) == 36, "failed missing chunks"): return true
        if not _check(int(_map_view.get_water_polygon_count()) == 0, "failed missing water"): return true
        terrain_node = _map_view.get_node_or_null("TerrainMesh")
        terrain_mesh = terrain_node.mesh
        if not _check(terrain_mesh.get_surface_count() == 36, "failed missing terrain surfaces"): return true
        meshes = _main.find_children("*", "MeshInstance3D", true, false)
        if not _check(meshes.size() == 2, "failed missing mesh children"): return true

        # Successful reload clears error.
        if not _check(_map_view.load_map_from_catalog(_catalog, "dustbowl_valley") == true, "clear error load"): return true
        if not _check(str(_map_view.get_last_error()) == "", "clear error"): return true

        # SimRoot bootstrap.
        if not _check(int(_sim.get_alive_entity_count()) == 0, "sim alive 0"): return true
        if not _check(_sim.load_map_from_catalog(_unloaded, "dustbowl_valley") == false, "sim unloaded load"): return true
        if not _check(str(_sim.get_last_error()) != "", "sim unloaded error"): return true
        var tick_unloaded = int(_sim.get_tick())
        var hash_unloaded = str(_sim.get_state_hash_hex())
        if not _check(_sim.load_map_from_catalog(_catalog, "missing_map") == false, "sim missing load"): return true
        if not _check(str(_sim.get_last_error()) != "", "sim missing error"): return true
        if not _check(int(_sim.get_tick()) == tick_unloaded, "sim missing tick unchanged"): return true
        if not _check(str(_sim.get_state_hash_hex()) == hash_unloaded, "sim missing hash unchanged"): return true

        _sim.set_paused(true)
        var tick_before = int(_sim.get_tick())
        var hash_before = str(_sim.get_state_hash_hex())
        if not _check(_sim.load_map_from_catalog(_catalog, "dustbowl_valley") == true, "sim dustbowl load"): return true
        if not _check(str(_sim.get_last_error()) == "", "sim dustbowl error"): return true
        if not _check(int(_sim.get_tick()) == 0, "sim tick 0"): return true
        if not _check(int(_sim.get_alive_entity_count()) == 0, "sim alive 0 after"): return true
        if not _check(str(_sim.get_state_hash_hex()).length() == 16, "sim hash len"): return true
        if not _check(str(_sim.get_state_hash_hex()) != hash_before, "sim hash changed"): return true
        _sim.set_paused(true)
        _post_load_hash = str(_sim.get_state_hash_hex())

        _step = 2
        _frame = 0
        return false
    elif _step == 2:
        OS.delay_msec(35)
        _frame += 1
        if _frame >= 3:
            if not _check(int(_sim.get_tick()) == 0, "step2 tick"): return true
            if not _check(str(_sim.get_state_hash_hex()) == _post_load_hash, "step2 hash"): return true
            _sim.set_paused(false)
            _step = 3
            _frame = 0
        return false
    elif _step == 3:
        OS.delay_msec(35)
        _frame += 1
        if _frame >= 10:
            if not _check(int(_sim.get_tick()) > 0, "step3 tick"): return true
            if not _check(str(_sim.get_state_hash_hex()).length() == 16, "step3 hash len"): return true
            if is_instance_valid(_unloaded):
                _unloaded.queue_free()
            if is_instance_valid(_catalog):
                _catalog.queue_free()
            if is_instance_valid(_main):
                _main.queue_free()
            _step = 4
            _frame = 0
        return false
    elif _step == 4:
        OS.delay_msec(35)
        _frame += 1
        if _frame >= 3:
            print("PHASE2_MAP_VIEW_PASS: terrain 36 chunks, border-aware geometry/normals/UVs, water mesh, and SimRoot map bootstrap verified")
            quit(0)
            return true
        return false
    return false

func _check(cond: bool, msg: String) -> bool:
    if not cond:
        _fail(msg)
        return false
    return true

func _fail(msg: String) -> void:
    _failed = true
    print("PHASE2_MAP_VIEW_FAIL: " + msg)
    quit(1)