# SPDX-License-Identifier: GPL-3.0-or-later
extends SceneTree

var _failed: bool = false
var _step: int = 0
var _frame: int = 0
var _main: Node = null
var _sim: Node = null
var _sel: Node = null
var _catalog: Node = null
var _unloaded: Node = null

func _initialize() -> void:
    var packed = load("res://scenes/Main.tscn")
    _main = packed.instantiate()
    root.add_child(_main)
    _sim = _main.get_node_or_null("SimRoot")
    _sel = _main.get_node_or_null("SelectionController")
    if _main == null or _sim == null or _sel == null:
        _fail("missing Main/SimRoot/SelectionController")
        return
    if not _main.get_node_or_null("StatusLabel"):
        _fail("missing StatusLabel")
        return
    if not _main.get_node_or_null("MapView"):
        _fail("missing MapView")
        return
    if not _main.get_node_or_null("ViewSync"):
        _fail("missing ViewSync")
        return
    if not _main.get_node_or_null("CameraRig"):
        _fail("missing CameraRig")
        return
    if not _main.get_node_or_null("CameraRig/Camera3D"):
        _fail("missing Camera3D")
        return

    var sel_methods = [
        "clear_selection", "select_slot", "toggle_slot", "replace_selection",
        "add_to_selection", "is_selected", "get_selected_count", "get_selected_slots",
        "get_primary_slot", "set_primary_slot", "set_attack_move_mode",
        "get_attack_move_mode", "set_capture_unlocked", "get_capture_unlocked",
        "resolve_context", "get_context_kind", "get_context_target_slot", "get_last_error",
    ]
    for method_name in sel_methods:
        if not _sel.has_method(method_name):
            _fail("SelectionController missing method " + method_name)
            return

    _catalog = ClassDB.instantiate("DataCatalog")
    root.add_child(_catalog)
    if not _catalog.load_data("res://data"):
        _fail("catalog load_data failed")
        return
    _unloaded = ClassDB.instantiate("DataCatalog")
    root.add_child(_unloaded)

    if not _sim.load_debug_scenario_from_catalog(_catalog, "dustbowl_valley"):
        _fail("debug scenario load failed")
        return
    _sim.set_paused(true)

    if int(_sel.get_selected_count()) != 0:
        _fail("initial selected count not 0")
        return
    var init_slots = _sel.get_selected_slots()
    if init_slots.size() != 0:
        _fail("initial selected slots not empty")
        return
    if int(_sel.get_primary_slot()) != -1:
        _fail("initial primary not -1")
        return
    if _sel.get_attack_move_mode():
        _fail("initial attack mode not false")
        return
    if _sel.get_capture_unlocked():
        _fail("initial capture unlocked not false")
        return
    if str(_sel.get_context_kind()) != "None":
        _fail("initial context kind not None")
        return
    if int(_sel.get_context_target_slot()) != -1:
        _fail("initial context target not -1")
        return
    if str(_sel.get_last_error()) != "":
        _fail("initial last error not empty")
        return

    _step = 1

func _process(delta: float) -> bool:
    if _failed:
        return true
    if _step == 0:
        return false
    if _step == 1:
        # Selection basics
        if not _check(_sel.select_slot(0) == true, "select_slot(0)"): return true
        if not _check(int(_sel.get_selected_count()) == 1, "count after select"): return true
        if not _check(_sel.is_selected(0), "is_selected(0)"): return true
        if not _check(int(_sel.get_primary_slot()) == 0, "primary after select"): return true
        if not _check(str(_sel.get_last_error()) == "", "error after select"): return true

        if not _check(_sel.toggle_slot(2) == true, "toggle_slot(2)"): return true
        if not _check(int(_sel.get_selected_count()) == 2, "count after toggle 2"): return true
        var slots = _sel.get_selected_slots()
        if not _check(slots.size() == 2 and int(slots[0]) == 0 and int(slots[1]) == 2, "slots [0,2]"): return true
        if not _check(int(_sel.get_primary_slot()) == 0, "primary after toggle 2"): return true

        if not _check(_sel.toggle_slot(0) == true, "toggle_slot(0)"): return true
        if not _check(int(_sel.get_selected_count()) == 1, "count after toggle 0"): return true
        if not _check(not _sel.is_selected(0), "is_selected(0) false"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary after toggle 0"): return true

        if not _check(_sel.toggle_slot(2) == true, "toggle_slot(2) remove"): return true
        if not _check(int(_sel.get_selected_count()) == 0, "count 0 after remove"): return true
        if not _check(int(_sel.get_primary_slot()) == -1, "primary -1 after remove"): return true

        if not _check(_sel.replace_selection(PackedInt32Array([0, 2, 2])) == true, "replace_selection"): return true
        if not _check(int(_sel.get_selected_count()) == 2, "count after replace"): return true
        slots = _sel.get_selected_slots()
        if not _check(slots.size() == 2 and int(slots[0]) == 0 and int(slots[1]) == 2, "replace slots"): return true
        if not _check(int(_sel.get_primary_slot()) == 0, "primary after replace"): return true

        if not _check(_sel.add_to_selection(PackedInt32Array([3])) == true, "add_to_selection"): return true
        if not _check(int(_sel.get_selected_count()) == 3, "count after add"): return true
        slots = _sel.get_selected_slots()
        if not _check(slots.size() == 3 and int(slots[0]) == 0 and int(slots[1]) == 2 and int(slots[2]) == 3, "add slots"): return true
        if not _check(int(_sel.get_primary_slot()) == 0, "primary after add"): return true

        if not _check(_sel.set_primary_slot(3) == true, "set_primary_slot(3)"): return true
        if not _check(int(_sel.get_primary_slot()) == 3, "primary 3"): return true
        if not _check(_sel.set_primary_slot(1) == false, "set_primary_slot(1) false"): return true
        if not _check(str(_sel.get_last_error()) != "", "error after bad primary"): return true
        if not _check(int(_sel.get_primary_slot()) == 3, "primary remains 3"): return true
        if not _check(_sel.set_primary_slot(2) == true, "set_primary_slot(2)"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary 2"): return true
        if not _check(str(_sel.get_last_error()) == "", "error cleared after good primary"): return true

        # Invalid slots
        if not _check(_sel.select_slot(-1) == false, "select_slot(-1)"): return true
        if not _check(str(_sel.get_last_error()) != "", "error after invalid select"): return true
        if not _check(int(_sel.get_selected_count()) == 3, "count unchanged invalid select"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary unchanged invalid select"): return true

        if not _check(_sel.select_slot(65536) == false, "select_slot(65536)"): return true
        if not _check(_sel.toggle_slot(65536) == false, "toggle_slot(65536)"): return true
        if not _check(_sel.replace_selection(PackedInt32Array([0, -1])) == false, "replace invalid"): return true
        if not _check(str(_sel.get_last_error()) != "", "error after replace invalid"): return true
        if not _check(int(_sel.get_selected_count()) == 3, "count unchanged replace invalid"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary unchanged replace invalid"): return true
        if not _check(_sel.add_to_selection(PackedInt32Array([1, 65536])) == false, "add invalid"): return true
        if not _check(int(_sel.get_selected_count()) == 3, "count unchanged add invalid"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary unchanged add invalid"): return true
        if not _check(_sel.set_primary_slot(65536) == false, "set_primary invalid"): return true
        if not _check(int(_sel.get_primary_slot()) == 2, "primary unchanged set_primary invalid"): return true
        if not _check(_sel.set_primary_slot(2) == true, "set_primary valid after invalid"): return true
        if not _check(str(_sel.get_last_error()) == "", "error cleared valid primary"): return true

        # Context resolution
        _sel.clear_selection()
        if not _check(int(_sel.get_selected_count()) == 0, "count after clear"): return true
        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, 0, false) == "None", "context none empty"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context target -1"): return true
        if not _check(str(_sel.get_last_error()) == "", "context error empty"): return true

        if not _check(_sel.replace_selection(PackedInt32Array([0, 2])) == true, "replace [0,2]"): return true

        if not _check(_sel.resolve_context(_sim, _unloaded, 1, true, 0, false) == "", "context unloaded empty"): return true
        if not _check(str(_sel.get_last_error()) != "", "context unloaded error"): return true
        if not _check(str(_sel.get_context_kind()) == "None", "cached kind None after unloaded"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "cached target -1 after unloaded"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, -1, false) == "", "context bad local player"): return true
        if not _check(str(_sel.get_last_error()) != "", "context bad local player error"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, 2, false) == "", "context local player 2 error"): return true
        if not _check(str(_sel.get_last_error()) != "", "context local player 2 error msg"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, -2, true, 0, false) == "", "context bad hovered -2"): return true
        if not _check(str(_sel.get_last_error()) != "", "context bad hovered -2 error"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 999, true, 0, false) == "Move", "context hovered 999 Move"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context 999 target -1"): return true
        if not _check(str(_sel.get_last_error()) == "", "context 999 error empty"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, 0, false) == "Attack", "context enemy slot1 Attack"): return true
        if not _check(int(_sel.get_context_target_slot()) == 1, "context enemy target 1"): return true
        if not _check(str(_sel.get_last_error()) == "", "context enemy error empty"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, 0, true) == "ForceAttack", "context enemy ForceAttack"): return true
        if not _check(int(_sel.get_context_target_slot()) == 1, "context force target 1"): return true

        if not _check(_sel.resolve_context(_sim, _catalog, 0, true, 0, false) == "Move", "context friendly slot0 Move"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context friendly target -1"): return true

        _sel.set_attack_move_mode(true)
        if not _check(_sel.get_attack_move_mode() == true, "attack mode true"): return true
        if not _check(_sel.resolve_context(_sim, _catalog, 0, true, 0, false) == "AttackMove", "context attack move"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context attackmove target -1"): return true
        if not _check(_sel.resolve_context(_sim, _catalog, -1, false, 0, false) == "None", "context no terrain None"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context none target -1"): return true
        _sel.set_attack_move_mode(false)
        if not _check(_sel.get_attack_move_mode() == false, "attack mode false"): return true

        # Context cache invalidation and failed-resolution atomicity
        if not _check(_sel.resolve_context(_sim, _catalog, 1, true, 0, false) == "Attack", "context cache enemy Attack"): return true
        if not _check(int(_sel.get_context_target_slot()) == 1, "context cache target 1"): return true
        if not _check(_sel.resolve_context(_sim, _unloaded, 1, true, 0, false) == "", "context cached unloaded empty"): return true
        if not _check(str(_sel.get_last_error()) != "", "context cached unloaded error"): return true
        if not _check(str(_sel.get_context_kind()) == "Attack", "cached kind Attack after unloaded"): return true
        if not _check(int(_sel.get_context_target_slot()) == 1, "cached target 1 after unloaded"): return true
        if not _check(_sel.toggle_slot(2) == true, "toggle_slot(2) invalidate cache"): return true
        if not _check(str(_sel.get_context_kind()) == "None", "context kind None after toggle"): return true
        if not _check(int(_sel.get_context_target_slot()) == -1, "context target -1 after toggle"): return true
        if not _check(_sel.toggle_slot(2) == true, "toggle_slot(2) restore"): return true
        slots = _sel.get_selected_slots()
        if not _check(slots.size() == 2 and int(slots[0]) == 0 and int(slots[1]) == 2, "selection restored [0,2]"): return true

        _sel.set_capture_unlocked(true)
        if not _check(_sel.get_capture_unlocked() == true, "capture unlocked true"): return true
        _sel.set_capture_unlocked(false)
        if not _check(_sel.get_capture_unlocked() == false, "capture unlocked false"): return true
        if not _check(str(_sel.get_last_error()) == "", "error empty after setters"): return true

        # Cleanup
        if is_instance_valid(_unloaded):
            _unloaded.queue_free()
        if is_instance_valid(_catalog):
            _catalog.queue_free()
        if is_instance_valid(_main):
            _main.queue_free()
        _step = 2
        _frame = 0
        return false

    elif _step == 2:
        _frame += 1
        if _frame < 3:
            return false
        print("PHASE2_SELECTION_PASS: selection state and context-order resolution verified")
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
    print("PHASE2_SELECTION_FAIL: " + msg)
    quit(1)
