# SPDX-License-Identifier: GPL-3.0-or-later
extends SceneTree

var _failed: bool = false
var _step: int = 0
var _frame: int = 0
var _main: Node = null
var _sim: Node = null
var _view: Node = null
var _catalog: Node = null
var _unloaded: Node = null
var _recorded_view0_id: int = 0
var _recorded_view1_id: int = 0

func _initialize() -> void:
    var packed = load("res://scenes/Main.tscn")
    _main = packed.instantiate()
    root.add_child(_main)
    _sim = _main.get_node_or_null("SimRoot")
    _view = _main.get_node_or_null("ViewSync")
    if _main == null or _sim == null or _view == null:
        _fail("missing Main/SimRoot/ViewSync")
        return
    if not _main.get_node_or_null("StatusLabel"):
        _fail("missing StatusLabel")
        return
    if not _main.get_node_or_null("MapView"):
        _fail("missing MapView")
        return
    if not _main.get_node_or_null("CameraRig"):
        _fail("missing CameraRig")
        return
    if not _main.get_node_or_null("CameraRig/Camera3D"):
        _fail("missing Camera3D")
        return

    var view_methods = [
        "configure_from_catalog", "register_model_scene", "sync_from_sim",
        "has_catalog", "get_last_error", "get_active_view_count",
        "get_pooled_view_count", "get_entity_slot_active", "get_entity_slot_owner",
    ]
    for method_name in view_methods:
        if not _view.has_method(method_name):
            _fail("ViewSync missing method " + method_name)
            return

    var sim_methods = [
        "load_debug_scenario_from_catalog", "get_render_alpha", "get_tick",
        "get_state_hash_hex", "set_paused", "get_alive_entity_count",
        "load_map_from_catalog", "get_last_error",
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

    if _view.has_catalog():
        _fail("initial has_catalog not false")
        return
    if int(_view.get_active_view_count()) != 0:
        _fail("initial active count not 0")
        return
    if int(_view.get_pooled_view_count()) != 0:
        _fail("initial pooled count not 0")
        return
    if str(_view.get_last_error()) != "":
        _fail("initial last_error not empty")
        return
    if int(_sim.get_alive_entity_count()) != 0:
        _fail("initial alive not 0")
        return

    _step = 1

func _process(delta: float) -> bool:
    if _failed:
        return true
    if _step == 0:
        return false
    if _step == 1:
        # sync before configure -> false
        if not _check(_view.sync_from_sim(_sim) == false, "pre-configure sync false"): return true
        if not _check(str(_view.get_last_error()) != "", "pre-configure sync error"): return true
        if not _check(int(_view.get_active_view_count()) == 0, "pre-configure active 0"): return true

        # debug scenario failure cases
        var tick_before = int(_sim.get_tick())
        var hash_before = str(_sim.get_state_hash_hex())
        if not _check(_sim.load_debug_scenario_from_catalog(_unloaded, "dustbowl_valley") == false, "debug unloaded load false"): return true
        if not _check(str(_sim.get_last_error()) != "", "debug unloaded error"): return true
        if not _check(_sim.load_debug_scenario_from_catalog(_catalog, "missing_map") == false, "debug missing map false"): return true
        if not _check(str(_sim.get_last_error()) != "", "debug missing map error"): return true
        if not _check(int(_sim.get_tick()) == tick_before, "debug fail tick unchanged"): return true
        if not _check(str(_sim.get_state_hash_hex()) == hash_before, "debug fail hash unchanged"): return true
        if not _check(int(_sim.get_alive_entity_count()) == 0, "debug fail alive unchanged"): return true

        # successful debug scenario load
        if not _check(_sim.load_debug_scenario_from_catalog(_catalog, "dustbowl_valley") == true, "debug load success"): return true
        if not _check(str(_sim.get_last_error()) == "", "debug load error empty"): return true
        if not _check(int(_sim.get_tick()) == 0, "debug tick 0"): return true
        if not _check(int(_sim.get_alive_entity_count()) == 4, "debug alive 4"): return true
        var hash_str = str(_sim.get_state_hash_hex())
        if not _check(hash_str.length() == 16, "debug hash len 16"): return true
        _sim.set_paused(true)
        var alpha = float(_sim.get_render_alpha())
        if not _check(alpha >= 0.0 and alpha <= 1.0, "render alpha range"): return true

        # configure
        if not _check(_view.configure_from_catalog(_unloaded) == false, "configure unloaded false"): return true
        if not _check(str(_view.get_last_error()) != "", "configure unloaded error"): return true
        if not _check(_view.has_catalog() == false, "configure unloaded has_catalog false"): return true
        if not _check(_view.configure_from_catalog(_catalog) == true, "configure success"): return true
        if not _check(str(_view.get_last_error()) == "", "configure success error empty"): return true
        if not _check(_view.has_catalog() == true, "configure has_catalog true"): return true

        # register synthetic scenes
        var model_names = ["CoalitionMBT", "SyndicateMBT", "CoalitionAssaultTrooper", "SyndicateShockTrooper"]
        for mn in model_names:
            var scene = load("res://tests/models/" + mn + ".tscn")
            if not _check(scene != null and scene is PackedScene, "load model scene " + mn): return true
            if not _check(_view.register_model_scene(mn, scene) == true, "register " + mn): return true
        var any_scene = load("res://tests/models/CoalitionMBT.tscn")
        if not _check(_view.register_model_scene("NoSuchTemplate", any_scene) == false, "register NoSuchTemplate false"): return true
        if not _check(str(_view.get_last_error()) != "", "register NoSuchTemplate error"): return true

        # first sync
        if not _check(_view.sync_from_sim(_sim) == true, "first sync true"): return true
        if not _check(str(_view.get_last_error()) == "", "first sync error empty"): return true
        if not _check(int(_view.get_active_view_count()) == 4, "first sync active 4"): return true
        if not _check(int(_view.get_pooled_view_count()) == 0, "first sync pooled 0"): return true
        for i in range(4):
            var vn = _view.get_node_or_null("View_" + str(i))
            if not _check(vn != null, "View_%d exists" % i): return true
            if not _check(vn is Node3D, "View_%d Node3D" % i): return true
            if not _check(vn.visible, "View_%d visible" % i): return true
        var view_child_count = 0
        for c in _view.get_children():
            if str(c.name).begins_with("View_"):
                view_child_count += 1
        if not _check(view_child_count == 4, "no duplicate views"): return true

        # transforms
        var v0 = _view.get_node_or_null("View_0")
        var v1 = _view.get_node_or_null("View_1")
        var v2 = _view.get_node_or_null("View_2")
        var v3 = _view.get_node_or_null("View_3")
        if not _check(v0 != null, "v0 exists"): return true
        if not _check(absf(v0.position.x - 800.0) <= 0.001, "v0 x"): return true
        if not _check(absf(v0.position.y - 0.0) <= 0.001, "v0 y"): return true
        if not _check(absf(v0.position.z + 800.0) <= 0.001, "v0 z"): return true
        if not _check(absf(v0.rotation.y - 0.0) <= 0.001, "v0 yaw"): return true
        if not _check(v1 != null, "v1 exists"): return true
        if not _check(absf(v1.position.x - 900.0) <= 0.001, "v1 x"): return true
        if not _check(absf(v1.position.y - 0.0) <= 0.001, "v1 y"): return true
        if not _check(absf(v1.position.z + 800.0) <= 0.001, "v1 z"): return true
        if not _check(absf(v1.rotation.y - deg_to_rad(90)) <= 0.001, "v1 yaw"): return true
        var turret1 = v1.get_node_or_null("TURRET")
        if not _check(turret1 != null, "v1 turret exists"): return true
        if not _check(absf(turret1.rotation.y - deg_to_rad(45)) <= 0.001, "turret yaw"): return true
        var pitch1 = turret1.get_node_or_null("PITCH")
        if not _check(pitch1 != null, "pitch exists"): return true
        if not _check(absf(pitch1.rotation.z - deg_to_rad(22.5)) <= 0.001, "pitch z"): return true
        if not _check(v2 != null, "v2 exists"): return true
        if not _check(absf(v2.position.x - 850.0) <= 0.001, "v2 x"): return true
        if not _check(absf(v2.position.y - 0.0) <= 0.001, "v2 y"): return true
        if not _check(absf(v2.position.z + 900.0) <= 0.001, "v2 z"): return true
        if not _check(absf(v2.rotation.y - 0.0) <= 0.001, "v2 yaw"): return true
        if not _check(v3 != null, "v3 exists"): return true
        if not _check(absf(v3.position.x - 950.0) <= 0.001, "v3 x"): return true
        if not _check(absf(v3.position.y - 0.0) <= 0.001, "v3 y"): return true
        if not _check(absf(v3.position.z + 900.0) <= 0.001, "v3 z"): return true
        if not _check(absf(v3.rotation.y - PI) <= 0.001, "v3 yaw PI"): return true

        # team colors
        var body0 = v0.get_node_or_null("Body")
        if not _check(body0 != null and body0 is MeshInstance3D, "body0"): return true
        var mat0 = body0.get_surface_override_material(0)
        if not _check(mat0 != null and mat0 is ShaderMaterial, "body0 override mat ShaderMaterial"): return true
        var shader_loaded = load("res://shaders/team_color.gdshader")
        if not _check(shader_loaded != null and shader_loaded is Shader, "shader load"): return true
        if not _check((mat0 as ShaderMaterial).shader == shader_loaded, "shader equality"): return true
        var color0 = body0.get_instance_shader_parameter("team_color")
        if not _check(color0 != null and color0 is Color, "color0 type"): return true
        var expected_color0 = Color(235.0 / 255.0, 195.0 / 255.0, 52.0 / 255.0)
        var c0: Color = color0
        if not _check(absf(c0.r - expected_color0.r) <= 0.001, "color0 r"): return true
        if not _check(absf(c0.g - expected_color0.g) <= 0.001, "color0 g"): return true
        if not _check(absf(c0.b - expected_color0.b) <= 0.001, "color0 b"): return true

        var body1 = v1.get_node_or_null("Body")
        if not _check(body1 != null, "body1"): return true
        var color1 = body1.get_instance_shader_parameter("team_color")
        if not _check(color1 != null and color1 is Color, "color1 type"): return true
        var expected_color1 = Color(210.0 / 255.0, 55.0 / 255.0, 55.0 / 255.0)
        var c1: Color = color1
        if not _check(absf(c1.r - expected_color1.r) <= 0.001, "color1 r"): return true
        if not _check(absf(c1.g - expected_color1.g) <= 0.001, "color1 g"): return true
        if not _check(absf(c1.b - expected_color1.b) <= 0.001, "color1 b"): return true

        # armor house-colored meshes also receive team color
        var armor0 = v0.get_node_or_null("Armor")
        if not _check(armor0 != null and armor0 is MeshInstance3D, "armor0"): return true
        var armor0_mat = armor0.get_surface_override_material(0)
        if not _check(armor0_mat != null and armor0_mat is ShaderMaterial, "armor0 override mat ShaderMaterial"): return true
        if not _check((armor0_mat as ShaderMaterial).shader == shader_loaded, "armor0 shader equality"): return true
        var armor_color0 = armor0.get_instance_shader_parameter("team_color")
        if not _check(armor_color0 != null and armor_color0 is Color, "armor_color0 type"): return true
        var ac0: Color = armor_color0
        if not _check(absf(ac0.r - expected_color0.r) <= 0.001, "armor_color0 r"): return true
        if not _check(absf(ac0.g - expected_color0.g) <= 0.001, "armor_color0 g"): return true
        if not _check(absf(ac0.b - expected_color0.b) <= 0.001, "armor_color0 b"): return true

        var armor1 = v1.get_node_or_null("Armor")
        if not _check(armor1 != null and armor1 is MeshInstance3D, "armor1"): return true
        var armor_color1 = armor1.get_instance_shader_parameter("team_color")
        if not _check(armor_color1 != null and armor_color1 is Color, "armor_color1 type"): return true
        var ac1: Color = armor_color1
        if not _check(absf(ac1.r - expected_color1.r) <= 0.001, "armor_color1 r"): return true
        if not _check(absf(ac1.g - expected_color1.g) <= 0.001, "armor_color1 g"): return true
        if not _check(absf(ac1.b - expected_color1.b) <= 0.001, "armor_color1 b"): return true

        # animation
        var anim2 = v2.get_node_or_null("AnimationPlayer")
        if not _check(anim2 != null and anim2 is AnimationPlayer, "anim2 exists"): return true
        if not _check(str(anim2.current_animation) == "Walk", "anim2 Walk"): return true
        var anim3 = v3.get_node_or_null("AnimationPlayer")
        if not _check(anim3 != null and anim3 is AnimationPlayer, "anim3 exists"): return true
        if not _check(str(anim3.current_animation) == "Idle", "anim3 Idle"): return true

        # repeated sync
        var pos0_before_repeat = v0.position
        if not _check(_view.sync_from_sim(_sim) == true, "repeat sync true"): return true
        if not _check(str(_view.get_last_error()) == "", "repeat sync error"): return true
        if not _check(int(_view.get_active_view_count()) == 4, "repeat active 4"): return true
        if not _check(int(_view.get_pooled_view_count()) == 0, "repeat pooled 0"): return true
        var v0_repeat = _view.get_node_or_null("View_0")
        if not _check(v0_repeat != null, "v0 repeat exists"): return true
        if not _check(v0_repeat.position == pos0_before_repeat, "v0 repeat pos identical"): return true
        var repeat_child_count = 0
        for c in _view.get_children():
            if str(c.name).begins_with("View_"):
                repeat_child_count += 1
        if not _check(repeat_child_count == 4, "repeat no duplicate views"): return true

        # unpause
        _sim.set_paused(false)
        _step = 2
        _frame = 0
        return false

    elif _step == 2:
        OS.delay_msec(35)
        _frame += 1
        if _frame < 8:
            return false
        _sim.set_paused(true)
        if not _check(int(_sim.get_tick()) > 0, "unpause tick > 0"): return true
        if not _view.sync_from_sim(_sim):
            _fail("sync after unpause failed: " + str(_view.get_last_error()))
            return true
        var v2u = _view.get_node_or_null("View_2")
        if not _check(v2u != null, "View_2 after unpause"): return true
        if not _check(v2u.position.x > 850.0, "View_2 moved +x after unpause"): return true
        if not _check(absf(v2u.position.z - (-900.0)) <= 0.05, "View_2 z stable after unpause"): return true
        var anim2u = v2u.get_node_or_null("AnimationPlayer")
        if anim2u != null:
            if not _check(str(anim2u.current_animation) == "Walk", "View_2 anim Walk after unpause"): return true
        var v0u = _view.get_node_or_null("View_0")
        if v0u != null:
            if not _check(absf(v0u.position.x - 800.0) <= 0.001, "View_0 x static after unpause"): return true
            if not _check(absf(v0u.position.y - 0.0) <= 0.001, "View_0 y static after unpause"): return true
            if not _check(absf(v0u.position.z + 800.0) <= 0.001, "View_0 z static after unpause"): return true
        _step = 3
        _frame = 0
        return false

    elif _step == 3:
        var v0p = _view.get_node_or_null("View_0")
        var v1p = _view.get_node_or_null("View_1")
        if v0p == null or v1p == null:
            _fail("missing views before pool step")
            return true
        _recorded_view0_id = int(v0p.get_instance_id())
        _recorded_view1_id = int(v1p.get_instance_id())

        if not _check(_sim.load_map_from_catalog(_catalog, "dustbowl_valley") == true, "pool: load empty map"): return true
        _sim.set_paused(true)
        if not _view.sync_from_sim(_sim):
            _fail("pool sync empty failed: " + str(_view.get_last_error()))
            return true
        if not _check(int(_view.get_active_view_count()) == 0, "pool active 0"): return true
        if not _check(int(_view.get_pooled_view_count()) == 4, "pool pooled 4"): return true
        var v0_absent = _view.get_node_or_null("View_0")
        if v0_absent != null and v0_absent.visible:
            _fail("View_0 still visible after pool")
            return true

        if not _check(_sim.load_debug_scenario_from_catalog(_catalog, "dustbowl_valley") == true, "pool: reload debug"): return true
        _sim.set_paused(true)
        if not _view.sync_from_sim(_sim):
            _fail("pool sync reload failed: " + str(_view.get_last_error()))
            return true
        if not _check(int(_view.get_active_view_count()) == 4, "pool active 4 after reload"): return true
        if not _check(int(_view.get_pooled_view_count()) == 0, "pool pooled 0 after reload"): return true
        var v0_new = _view.get_node_or_null("View_0")
        var v1_new = _view.get_node_or_null("View_1")
        if v0_new == null or v1_new == null:
            _fail("views missing after pool reuse")
            return true
        if not _check(int(v0_new.get_instance_id()) == _recorded_view0_id, "View_0 instance reused"): return true
        if not _check(int(v1_new.get_instance_id()) == _recorded_view1_id, "View_1 instance reused"): return true
        if not v0_new.visible or not v1_new.visible:
            _fail("reused views not visible")
            return true
        if not _check(absf(v0_new.position.x - 800.0) <= 0.001, "reused View_0 x"): return true
        if not _check(absf(v0_new.position.y - 0.0) <= 0.001, "reused View_0 y"): return true
        if not _check(absf(v0_new.position.z + 800.0) <= 0.001, "reused View_0 z"): return true
        var t1r = v1_new.get_node_or_null("TURRET")
        if t1r != null:
            if not _check(absf(t1r.rotation.y - deg_to_rad(45)) <= 0.001, "reused turret yaw"): return true
        _step = 4
        _frame = 0
        return false

    elif _step == 4:
        OS.delay_msec(35)
        _frame += 1
        if _frame < 1:
            return false
        if is_instance_valid(_unloaded):
            _unloaded.queue_free()
        if is_instance_valid(_catalog):
            _catalog.queue_free()
        if is_instance_valid(_main):
            _main.queue_free()
        _step = 5
        _frame = 0
        return false

    elif _step == 5:
        OS.delay_msec(35)
        _frame += 1
        if _frame < 3:
            return false
        print("PHASE2_VIEW_SYNC_PASS: 4 pooled entity views, interpolation transforms, team colors, turret/pitch, animation, and debug bootstrap verified")
        quit(0)
        return true

    return false

func _check(cond: bool, msg: String) -> bool:
    if not cond:
        _fail(msg)
        return false
    return true

func _fail(msg: String) -> void:
    _failed = true
    print("PHASE2_VIEW_SYNC_FAIL: " + msg)
    quit(1)