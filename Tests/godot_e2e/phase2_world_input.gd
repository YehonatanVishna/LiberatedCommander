# SPDX-License-Identifier: GPL-3.0-or-later
extends SceneTree

var _failed: bool = false
var _step: int = 0
var _frame: int = 0
var _main: Node = null
var _sim: Node = null
var _map_view: Node = null
var _sel: Node = null
var _ic: Node = null
var _wi: Node = null
var _rig: Node = null
var _cam: Camera3D = null
var _catalog: Node = null
var _unloaded: Node = null
var _loaded: Node = null

func _initialize() -> void:
    var packed = load("res://scenes/Main.tscn")
    if packed == null:
        _fail("Main.tscn failed to load")
        return
    _main = packed.instantiate()
    root.add_child(_main)
    _sim = _main.get_node_or_null("SimRoot")
    _map_view = _main.get_node_or_null("MapView")
    _sel = _main.get_node_or_null("SelectionController")
    _ic = _main.get_node_or_null("InputController")
    _wi = _main.get_node_or_null("WorldInput")
    _rig = _main.get_node_or_null("CameraRig")
    if _main == null or _sim == null or _map_view == null or _sel == null or _ic == null or _wi == null or _rig == null:
        _fail("missing Main/sim/view/selection/input/world-input/camera nodes")
        return
    if not _main.get_node_or_null("StatusLabel"):
        _fail("missing StatusLabel")
        return
    if not _main.get_node_or_null("ViewSync"):
        _fail("missing ViewSync")
        return
    if not _main.get_node_or_null("CameraRig/Camera3D"):
        _fail("missing Camera3D")
        return
    _cam = _main.get_node_or_null("CameraRig/Camera3D")
    if _cam == null:
        _fail("missing Camera3D handle")
        return
    if not (_ic.get_index() < _wi.get_index() and _wi.get_index() < _rig.get_index()):
        _fail("WorldInput node order must be after InputController before CameraRig")
        return

    var wi_methods = [
        "configure_from_catalog", "is_configured", "handle_input_event", "is_pointer_pressed",
        "get_press_button", "set_local_player", "get_local_player", "get_last_route",
        "get_last_pick_slot", "has_last_target", "get_last_target_x", "get_last_target_y",
        "get_last_error",
    ]
    for method_name in wi_methods:
        if not _wi.has_method(method_name):
            _fail("WorldInput missing method " + method_name)
            return

    var sim_methods = [
        "issue_context_order", "get_pending_command_count", "get_applied_command_count",
        "get_rejected_command_count", "get_entity_brain_order", "get_entity_brain_order_target_slot",
        "get_entity_brain_order_target_x_raw", "get_entity_brain_order_target_y_raw",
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
    _loaded = _catalog
    _unloaded = ClassDB.instantiate("DataCatalog")
    root.add_child(_unloaded)
    if not _sim.load_debug_scenario_from_catalog(_loaded, "dustbowl_valley"):
        _fail("debug scenario load failed")
        return
    _sim.set_paused(true)

    if not _check(int(_sim.get_pending_command_count()) == 0, "initial pending not 0"): return
    if not _check(int(_sim.get_applied_command_count()) == 0, "initial applied not 0"): return
    if not _check(int(_sim.get_rejected_command_count()) == 0, "initial rejected not 0"): return
    if not _check(str(_sim.get_entity_brain_order(0)) == "idle", "initial brain0 not idle"): return
    if not _check(str(_sim.get_entity_brain_order(2)) == "move_to", "initial brain2 not move_to"): return
    if not _check(int(_sim.get_entity_brain_order_target_x_raw(2)) == 950 * 65536, "initial brain2 target x"): return
    if not _check(int(_sim.get_entity_brain_order_target_y_raw(2)) == 900 * 65536, "initial brain2 target y"): return
    if not _check(str(_sim.get_entity_brain_order(1)) == "idle", "initial brain1 not idle"): return
    if not _check(str(_sim.get_entity_brain_order(99)) == "", "initial brain99 not empty"): return
    if not _check(int(_sim.get_entity_brain_order_target_slot(99)) == -1, "initial brain99 target slot"): return
    if not _check(int(_sim.get_entity_brain_order_target_x_raw(99)) == 0, "initial brain99 target x"): return
    if not _check(int(_sim.get_entity_brain_order_target_y_raw(99)) == 0, "initial brain99 target y"): return

    _step = 1

func _process(_delta: float) -> bool:
    if _failed:
        return true
    if _step == 1:
        if not _check(_wi.is_processing_unhandled_input(), "WorldInput not processing unhandled input"): return true
        if not _check(not _wi.is_configured(), "initial WorldInput configured"): return true
        if not _check(not _wi.is_pointer_pressed(), "initial pointer pressed"): return true
        if not _check(str(_wi.get_press_button()) == "", "initial press button not empty"): return true
        if not _check(int(_wi.get_local_player()) == 0, "initial local player not 0"): return true
        if not _check(str(_wi.get_last_route()) == "", "initial last route not empty"): return true
        if not _check(int(_wi.get_last_pick_slot()) == -1, "initial pick slot not -1"): return true
        if not _check(not _wi.has_last_target(), "initial has_last_target not false"): return true
        if not _check(_near(_wi.get_last_target_x(), 0.0, 0.001) and _near(_wi.get_last_target_y(), 0.0, 0.001), "initial target not 0"): return true
        if not _check(str(_wi.get_last_error()) == "", "initial last_error not empty"): return true
        if not _check(not _ic.is_configured(), "initial InputController configured"): return true
        _step = 2
        return false
    elif _step == 2:
        if not _step2_error_paths(): return true
        _step = 3
        return false
    elif _step == 3:
        if not _step3_left_click_selection(): return true
        _step = 4
        return false
    elif _step == 4:
        if not _step4_box_select(): return true
        _step = 5
        return false
    elif _step == 5:
        if not _step5_context_orders(): return true
        _step = 6
        return false
    elif _step == 6:
        if not _step6_context_order_errors(): return true
        _sim.set_paused(false)
        _step = 7
        _frame = 0
        return false
    elif _step == 7:
        OS.delay_msec(35)
        _frame += 1
        if _frame < 8:
            return false
        _sim.set_paused(true)
        if not _step7_first_drain_and_direct_attack(): return true
        _sim.set_paused(false)
        _step = 8
        _frame = 0
        return false
    elif _step == 8:
        OS.delay_msec(35)
        _frame += 1
        if _frame < 4:
            return false
        _sim.set_paused(true)
        if not _step8_second_drain_and_camera(): return true
        _step = 9
        return false
    elif _step == 9:
        if not _step9_modal_routing(): return true
        if is_instance_valid(_unloaded):
            _unloaded.queue_free()
        if is_instance_valid(_loaded):
            _loaded.queue_free()
        if is_instance_valid(_main):
            _main.queue_free()
        _step = 10
        _frame = 0
        return false
    elif _step == 10:
        _frame += 1
        if _frame < 3:
            return false
        print("PHASE2_WORLD_INPUT_PASS: live pointer intake, picking, selection, context orders, and camera controls verified")
        quit(0)
        return true
    return false

func _step2_error_paths() -> bool:
    var center = Vector2(root.get_visible_rect().size.x * 0.5, root.get_visible_rect().size.y * 0.5)
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, true, center)) != true:
        return _check(false, "unconfigured press not accepted")
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)) != false:
        return _check(false, "unconfigured release not rejected")
    if str(_wi.get_last_route()) != "":
        return _check(false, "unconfigured release changed route")
    if str(_wi.get_last_error()) != "input controller is not configured":
        return _check(false, "unconfigured release error mismatch: " + str(_wi.get_last_error()))

    if not _ic.configure_from_catalog(_loaded):
        return _check(false, "InputController configure failed")
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, true, center)) != true:
        return _check(false, "second press not accepted")
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)) != false:
        return _check(false, "second release should fail without catalog")
    if str(_wi.get_last_route()) != "SelectWorld":
        return _check(false, "second release route not SelectWorld: " + str(_wi.get_last_route()))
    if str(_wi.get_last_error()) != "data catalog is not configured":
        return _check(false, "second release error mismatch: " + str(_wi.get_last_error()))
    if int(_sel.get_selected_count()) != 0:
        return _check(false, "selection changed on failed second click")

    if _wi.configure_from_catalog(_unloaded):
        return _check(false, "configure unloaded returned true")
    if str(_wi.get_last_error()) != "data catalog has no loaded database":
        return _check(false, "configure unloaded error mismatch")
    if _wi.is_configured():
        return _check(false, "WorldInput configured after unloaded configure")
    if not _wi.configure_from_catalog(_loaded):
        return _check(false, "configure loaded returned false")
    if str(_wi.get_last_error()) != "":
        return _check(false, "configure loaded left error")
    if not _wi.is_configured():
        return _check(false, "WorldInput not configured after loaded configure")

    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)):
        return _check(false, "release without press returned true")
    if str(_wi.get_last_error()) != "no active pointer press":
        return _check(false, "release without press error mismatch")

    if not _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, true, center)):
        return _check(false, "left press rejected")
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, true, center)):
        return _check(false, "second active press accepted")
    if str(_wi.get_last_error()) != "pointer press already active":
        return _check(false, "active press error mismatch")
    if not _wi.is_pointer_pressed():
        return _check(false, "pointer not pressed after double press")
    if str(_wi.get_press_button()) != "Left":
        return _check(false, "press button not Left")
    if not _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)):
        return _check(false, "release after double press failed")
    if _wi.is_pointer_pressed():
        return _check(false, "pointer still pressed after release")

    if not _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, true, center)):
        return _check(false, "mismatch left press rejected")
    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_RIGHT, false, center)):
        return _check(false, "mismatched right release accepted")
    if str(_wi.get_last_error()) != "pointer release button mismatch":
        return _check(false, "mismatch error mismatch")
    if not _wi.is_pointer_pressed() or str(_wi.get_press_button()) != "Left":
        return _check(false, "press not preserved after mismatch")
    if not _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)):
        return _check(false, "left release after mismatch failed")
    if _wi.is_pointer_pressed():
        return _check(false, "pointer still pressed after mismatch resolution")
    if str(_wi.get_last_error()) != "":
        return _check(false, "error not cleared after successful dispatch")

    if _wi.handle_input_event(_mouse_event(MOUSE_BUTTON_LEFT, false, center)):
        return _check(false, "release without press (error probe) returned true")
    if str(_wi.get_last_error()) != "no active pointer press":
        return _check(false, "probe error mismatch")
    if _wi.handle_input_event(InputEventKey.new()):
        return _check(false, "non-mouse event returned true")
    if str(_wi.get_last_error()) != "no active pointer press":
        return _check(false, "non-mouse event changed error")

    if _wi.set_local_player(-1):
        return _check(false, "set_local_player(-1) returned true")
    if str(_wi.get_last_error()) != "invalid local player":
        return _check(false, "invalid local player error mismatch")
    if int(_wi.get_local_player()) != 0:
        return _check(false, "local player changed on invalid argument")
    if not _wi.set_local_player(1):
        return _check(false, "set_local_player(1) returned false")
    if int(_wi.get_local_player()) != 1:
        return _check(false, "local player not updated to 1")
    if str(_wi.get_last_error()) != "":
        return _check(false, "error not cleared after valid local player")
    if not _wi.set_local_player(0):
        return _check(false, "reset local player returned false")
    if int(_wi.get_local_player()) != 0:
        return _check(false, "local player not reset to 0")

    if not _check(_map_view.load_map_from_catalog(_loaded, "dustbowl_valley"), "g3 map load failed"): return false
    if not _check(_rig.configure_from_catalog(_loaded), "rig configure failed"): return false
    if not _check(_rig.set_map_from_catalog(_loaded, "dustbowl_valley"), "rig set map failed"): return false
    return true

func _step3_left_click_selection() -> bool:
    var p0 = _screen_at(800.0, 800.0)
    var p1 = _screen_at(900.0, 800.0)
    var empty = _screen_at(700.0, 700.0)

    if not _check(_click(MOUSE_BUTTON_LEFT, p0), "click slot0 failed"): return false
    if not _check(str(_wi.get_last_route()) == "SelectWorld", "click slot0 route"): return false
    if not _check(int(_wi.get_last_pick_slot()) == 0, "click slot0 pick"): return false
    if not _check(_check_slots([0]), "click slot0 slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 0, "click slot0 primary"): return false
    if not _check(str(_wi.get_last_error()) == "", "click slot0 error"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, p1), "click slot1 failed"): return false
    if not _check(int(_wi.get_last_pick_slot()) == 1, "click slot1 pick"): return false
    if not _check(_check_slots([1]), "click slot1 slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 1, "click slot1 selection"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, p0, true), "shift-click slot0 failed"): return false
    if not _check(int(_wi.get_last_pick_slot()) == 0, "shift-click slot0 pick"): return false
    if not _check(_check_slots([0, 1]), "shift-click slot0 slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 1, "shift-click slot0 primary preserved"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, p1, true), "shift-click slot1 failed"): return false
    if not _check(int(_wi.get_last_pick_slot()) == 1, "shift-click slot1 pick"): return false
    if not _check(_check_slots([0]), "shift-click slot1 slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 0, "shift-click slot1 primary"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, empty), "click empty terrain failed"): return false
    if not _check(str(_wi.get_last_route()) == "SelectWorld", "click empty route"): return false
    if not _check(int(_wi.get_last_pick_slot()) == -1, "click empty pick"): return false
    if not _check(int(_sel.get_selected_count()) == 0, "click empty did not clear selection"): return false
    if not _check(int(_sel.get_primary_slot()) == -1, "click empty primary"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, p0), "reselect slot0 failed"): return false
    if not _check(_click(MOUSE_BUTTON_LEFT, empty, true), "shift-click empty failed"): return false
    if not _check(int(_wi.get_last_pick_slot()) == -1, "shift-click empty pick"): return false
    if not _check(_check_slots([0]), "shift-click empty slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 0, "shift-click empty changed primary"): return false
    return true

func _step4_box_select() -> bool:
    var p0 = _screen_at(800.0, 800.0)
    var p1 = _screen_at(900.0, 800.0)
    var p2 = _screen_at(850.0, 900.0)
    var p3 = _screen_at(950.0, 900.0)
    var min_x = minf(minf(p0.x, p1.x), minf(p2.x, p3.x))
    var max_x = maxf(maxf(p0.x, p1.x), maxf(p2.x, p3.x))
    var min_y = minf(minf(p0.y, p1.y), minf(p2.y, p3.y))
    var max_y = maxf(maxf(p0.y, p1.y), maxf(p2.y, p3.y))
    var corner_a = Vector2(min_x - 20.0, min_y - 20.0)
    var corner_b = Vector2(max_x + 20.0, max_y + 20.0)

    if not _check(_drag(MOUSE_BUTTON_LEFT, corner_a, corner_b), "box select drag failed"): return false
    if not _check(str(_wi.get_last_route()) == "BoxSelect", "box select route"): return false
    if not _check(_check_slots([0, 2]), "box select slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 0, "box select primary"): return false
    if not _check(str(_wi.get_last_error()) == "", "box select error"): return false

    if not _check(_click(MOUSE_BUTTON_LEFT, p1), "select enemy slot1 failed"): return false
    if not _check(_check_slots([1]), "enemy slot1 slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 1, "enemy slot1 primary"): return false
    if not _check(_drag(MOUSE_BUTTON_LEFT, corner_a, corner_b, true), "shift box select drag failed"): return false
    if not _check(str(_wi.get_last_route()) == "BoxSelect", "shift box select route"): return false
    if not _check(_check_slots([0, 1, 2]), "shift box select slots"): return false
    if not _check(int(_sel.get_primary_slot()) == 1, "shift box select primary"): return false

    if not _check(_drag(MOUSE_BUTTON_LEFT, Vector2(5.0, 5.0), Vector2(80.0, 80.0)), "empty box drag failed"): return false
    if not _check(str(_wi.get_last_route()) == "BoxSelect", "empty box route"): return false
    if not _check(int(_sel.get_selected_count()) == 0, "empty box did not clear selection"): return false
    return true

func _step5_context_orders() -> bool:
    var p1 = _screen_at(900.0, 800.0)
    var ground = _screen_at(700.0, 700.0)

    if not _check(_sel.select_slot(0), "select slot0 for context"): return false
    if not _check(int(_sim.get_pending_command_count()) == 0, "context pending before first click not 0"): return false
    if not _check(_click(MOUSE_BUTTON_RIGHT, p1), "right click enemy failed"): return false
    if not _check(str(_wi.get_last_route()) == "ContextOrder", "right click route"): return false
    if not _check(int(_wi.get_last_pick_slot()) == 1, "right click pick"): return false
    if not _check(_wi.has_last_target(), "right click has no terrain target"): return false
    if not _check(_near(_wi.get_last_target_x(), 900.0, 5.0) and _near(_wi.get_last_target_y(), 800.0, 5.0), "right click target not near 900,800"): return false
    if not _check(str(_sel.get_context_kind()) == "Attack", "enemy context not Attack: " + str(_sel.get_context_kind())): return false
    if not _check(int(_sel.get_context_target_slot()) == 1, "enemy context target slot"): return false
    if not _check(str(_wi.get_last_error()) == "", "enemy context error"): return false
    if not _check(int(_sim.get_pending_command_count()) == 1, "enemy context pending not 1"): return false

    Input.action_press("force_attack")
    var force_ok = _click(MOUSE_BUTTON_RIGHT, p1)
    Input.action_release("force_attack")
    if not _check(force_ok, "force attack right click failed"): return false
    if not _check(str(_sel.get_context_kind()) == "ForceAttack", "force attack context: " + str(_sel.get_context_kind())): return false
    if not _check(int(_sel.get_context_target_slot()) == 1, "force attack target slot"): return false
    if not _check(int(_sim.get_pending_command_count()) == 2, "force attack pending not 2"): return false

    if not _check(_click(MOUSE_BUTTON_RIGHT, ground), "right click ground failed"): return false
    if not _check(str(_wi.get_last_route()) == "ContextOrder", "ground click route"): return false
    if not _check(int(_wi.get_last_pick_slot()) == -1, "ground click pick"): return false
    if not _check(_wi.has_last_target(), "ground click has no target"): return false
    if not _check(_near(_wi.get_last_target_x(), 700.0, 5.0) and _near(_wi.get_last_target_y(), 700.0, 5.0), "ground target not near 700,700"): return false
    if not _check(str(_sel.get_context_kind()) == "Move", "ground context not Move: " + str(_sel.get_context_kind())): return false
    if not _check(int(_sim.get_pending_command_count()) == 3, "ground move pending not 3"): return false

    _sel.set_attack_move_mode(true)
    var attack_move_ok = _click(MOUSE_BUTTON_RIGHT, ground)
    if not _check(attack_move_ok, "attack move right click failed"): return false
    if not _check(str(_sel.get_context_kind()) == "AttackMove", "attack move context: " + str(_sel.get_context_kind())): return false
    if not _check(int(_sim.get_pending_command_count()) == 4, "attack move pending not 4"): return false
    _sel.set_attack_move_mode(false)

    _sel.clear_selection()
    if not _check(_click(MOUSE_BUTTON_RIGHT, ground), "right click cleared selection failed"): return false
    if not _check(str(_sel.get_context_kind()) == "None", "cleared selection context not None: " + str(_sel.get_context_kind())): return false
    if not _check(int(_sim.get_pending_command_count()) == 4, "cleared selection pending changed"): return false
    if not _check(str(_wi.get_last_error()) == "", "cleared selection error"): return false
    return true

func _step6_context_order_errors() -> bool:
    # Paused error-path checks.
    if not _check(_sim.issue_context_order("Bogus", PackedInt32Array([]), -1, 0.0, 0.0, 0) == false, "bogus issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "unknown context order kind", "bogus issue error: " + str(_sim.get_last_error())): return false
    if not _check(int(_sim.get_pending_command_count()) == 4, "bogus issue pending changed"): return false
    if not _check(int(_sim.get_rejected_command_count()) == 0, "bogus issue rejected changed"): return false

    if not _check(_sim.issue_context_order("None", PackedInt32Array([]), -1, 0.0, 0.0, 9) == true, "none issue expected true"): return false
    if not _check(str(_sim.get_last_error()) == "", "none issue error: " + str(_sim.get_last_error())): return false
    if not _check(int(_sim.get_pending_command_count()) == 4, "none issue pending changed"): return false

    if not _check(_sim.issue_context_order("Capture", PackedInt32Array([]), -1, 0.0, 0.0, 0) == false, "capture issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "context order is not supported by simulation", "capture issue error"): return false

    if not _check(_sim.issue_context_order("Move", PackedInt32Array([]), -1, 700.0, 700.0, 0) == false, "move empty issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "context order has no units", "move empty issue error"): return false

    if not _check(_sim.issue_context_order("Move", PackedInt32Array([0]), -1, NAN, 700.0, 0) == false, "move nan issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "context order target coordinate is invalid", "move nan issue error"): return false

    if not _check(_sim.issue_context_order("Move", PackedInt32Array([0]), -1, 700.0, 700.0, 9) == false, "move bad player issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "invalid local player", "move bad player issue error"): return false

    if not _check(_sim.issue_context_order("Attack", PackedInt32Array([0]), -1, 0.0, 0.0, 0) == false, "attack bad target issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "context order target is invalid", "attack bad target issue error"): return false

    if not _check(_sim.issue_context_order("Attack", PackedInt32Array([0]), 99, 0.0, 0.0, 0) == false, "attack missing target issue expected false"): return false
    if not _check(str(_sim.get_last_error()) == "context order target is invalid", "attack missing target issue error"): return false
    return true

func _step7_first_drain_and_direct_attack() -> bool:
    if not _check(int(_sim.get_tick()) > 0, "drain tick not > 0"): return false
    if not _check(int(_sim.get_pending_command_count()) == 0, "drain pending not 0"): return false
    if not _check(int(_sim.get_applied_command_count()) == 4, "drain applied not 4"): return false
    if not _check(int(_sim.get_rejected_command_count()) == 0, "drain rejected not 0"): return false
    if not _check(str(_sim.get_entity_brain_order(0)) == "attack_move", "drain brain0 not attack_move: " + str(_sim.get_entity_brain_order(0))): return false
    if not _check(int(_sim.get_entity_brain_order_target_slot(0)) == -1, "drain brain0 target slot"): return false
    var x_raw = int(_sim.get_entity_brain_order_target_x_raw(0))
    var y_raw = int(_sim.get_entity_brain_order_target_y_raw(0))
    if not _check(abs(x_raw - 700 * 65536) <= 10 * 65536, "drain brain0 target x raw"): return false
    if not _check(abs(y_raw - 700 * 65536) <= 10 * 65536, "drain brain0 target y raw"): return false

    # Direct valid issuance filtering.
    if not _check(_sim.issue_context_order("Attack", PackedInt32Array([0, 1, 99]), 1, 0.0, 0.0, 0) == true, "direct attack issue expected true"): return false
    if not _check(str(_sim.get_last_error()) == "", "direct attack issue error"): return false
    if not _check(int(_sim.get_pending_command_count()) == 1, "direct attack pending not 1"): return false
    return true

func _step8_second_drain_and_camera() -> bool:
    if not _check(int(_sim.get_pending_command_count()) == 0, "direct drain pending not 0"): return false
    if not _check(int(_sim.get_applied_command_count()) == 5, "direct drain applied not 5"): return false
    if not _check(int(_sim.get_rejected_command_count()) == 0, "direct drain rejected not 0"): return false
    # Debug scenario shroud never reveals slot1, so phase 5 clears the invisible AttackTarget to Idle.
    if not _check(str(_sim.get_entity_brain_order(0)) == "idle", "direct brain0 not idle: " + str(_sim.get_entity_brain_order(0))): return false
    if not _check(int(_sim.get_entity_brain_order_target_slot(0)) == -1, "direct brain0 target slot"): return false
    if not _check(int(_sim.get_entity_brain_order_target_x_raw(0)) == 0, "direct brain0 target x"): return false
    if not _check(int(_sim.get_entity_brain_order_target_y_raw(0)) == 0, "direct brain0 target y"): return false
    return _step_camera_controls()

func _step_camera_controls() -> bool:
    var previous_route = str(_wi.get_last_route())
    var previous_pick = int(_wi.get_last_pick_slot())
    var previous_has_target = _wi.has_last_target()
    var previous_target_x = float(_wi.get_last_target_x())
    var previous_target_y = float(_wi.get_last_target_y())
    var selected_before = _sel.get_selected_count()

    var height_before = float(_rig.get_height())
    if not _check(_near(height_before, 380.0, 0.001), "camera height not 380 before wheel"): return false
    if not _check(_wi.handle_input_event(_mouse_event(MOUSE_BUTTON_WHEEL_UP, true, Vector2(640.0, 360.0))), "wheel up failed"): return false
    if not _check(_near(_rig.get_height(), height_before - 10.0, 0.001), "wheel up height not decreased"): return false
    if not _check(str(_wi.get_last_error()) == "", "wheel up error"): return false
    if not _check(_wi.handle_input_event(_mouse_event(MOUSE_BUTTON_WHEEL_DOWN, true, Vector2(640.0, 360.0))), "wheel down failed"): return false
    if not _check(_near(_rig.get_height(), height_before, 0.001), "wheel down height not restored"): return false
    if not _check(str(_wi.get_last_error()) == "", "wheel down error"): return false
    if not _check(str(_wi.get_last_route()) == previous_route, "wheel changed route"): return false
    if not _check(int(_wi.get_last_pick_slot()) == previous_pick, "wheel changed pick"): return false
    if not _check(_wi.has_last_target() == previous_has_target, "wheel changed has_target"): return false
    if not _check(_near(_wi.get_last_target_x(), previous_target_x, 0.001) and _near(_wi.get_last_target_y(), previous_target_y, 0.001), "wheel changed target"): return false

    var pivot_x_before = float(_rig.get_pivot_x())
    var pivot_y_before = float(_rig.get_pivot_y())
    if not _check(_drag(MOUSE_BUTTON_RIGHT, Vector2(400.0, 400.0), Vector2(500.0, 400.0)), "right drag pan failed"): return false
    if not _check(str(_wi.get_last_route()) == "CameraScroll", "right drag route"): return false
    if not _check(int(_sel.get_selected_count()) == selected_before, "right drag changed selection"): return false
    var viewport_height = float(root.get_visible_rect().size.y)
    var expected_pan = 2.0 * 380.0 * tan(deg_to_rad(25.0)) / viewport_height * 100.0
    if not _check(_near(float(_rig.get_pivot_x()), pivot_x_before + expected_pan, 0.05), "camera pan x mismatch: " + str(_rig.get_pivot_x())): return false
    if not _check(_near(float(_rig.get_pivot_y()), pivot_y_before, 0.001), "camera pan y changed"): return false
    if not _check(str(_wi.get_last_error()) == "", "right drag pan error"): return false
    return true

func _step9_modal_routing() -> bool:
    if not _check(_sel.select_slot(0), "select slot0 for modal"): return false
    if not _check(_ic.set_input_mode("Placement"), "set Placement mode"): return false
    if not _check(_click(MOUSE_BUTTON_LEFT, Vector2(300.0, 300.0)), "modal left click failed"): return false
    if not _check(str(_wi.get_last_route()) == "ModalConfirm", "modal left click route"): return false
    if not _check(_check_slots([0]), "modal left click slots"): return false
    if not _check(str(_ic.get_input_mode()) == "Placement", "modal left click changed mode"): return false
    if not _check(str(_wi.get_last_error()) == "", "modal left click error"): return false

    if not _check(_drag(MOUSE_BUTTON_LEFT, Vector2(100.0, 100.0), Vector2(300.0, 300.0)), "modal left drag failed"): return false
    if not _check(str(_wi.get_last_route()) == "None", "modal left drag route"): return false
    if not _check(_check_slots([0]), "modal left drag slots"): return false
    if not _check(str(_ic.get_input_mode()) == "Placement", "modal left drag changed mode"): return false
    if not _check(str(_wi.get_last_error()) == "", "modal left drag error"): return false

    if not _check(_click(MOUSE_BUTTON_RIGHT, Vector2(300.0, 300.0)), "modal right click failed"): return false
    if not _check(str(_wi.get_last_route()) == "ModalCancel", "modal right click route"): return false
    if not _check(str(_ic.get_input_mode()) == "Normal", "modal cancel did not restore Normal"): return false
    if not _check(_check_slots([0]), "modal cancel slots"): return false
    if not _check(str(_wi.get_last_error()) == "", "modal cancel error"): return false
    return true

func _screen_at(sage_x: float, sage_y: float) -> Vector2:
    var ground = float(_map_view.height_at_world(sage_x, sage_y))
    return _cam.unproject_position(Vector3(sage_x, ground, -sage_y))

func _mouse_event(button: int, pressed: bool, pos: Vector2, shift: bool = false) -> InputEventMouseButton:
    var ev = InputEventMouseButton.new()
    ev.button_index = button
    ev.pressed = pressed
    ev.position = pos
    ev.shift_pressed = shift
    return ev

func _click(button: int, pos: Vector2, shift: bool = false) -> bool:
    if not _wi.handle_input_event(_mouse_event(button, true, pos, shift)):
        return false
    return _wi.handle_input_event(_mouse_event(button, false, pos, shift))

func _drag(button: int, from_pos: Vector2, to_pos: Vector2, shift: bool = false) -> bool:
    if not _wi.handle_input_event(_mouse_event(button, true, from_pos, shift)):
        return false
    return _wi.handle_input_event(_mouse_event(button, false, to_pos, shift))

func _near(actual: float, expected: float, tolerance: float) -> bool:
    return is_finite(actual) and is_finite(expected) and absf(actual - expected) <= tolerance

func _check_slots(expected: Array) -> bool:
    var slots = _sel.get_selected_slots()
    if slots.size() != expected.size():
        return false
    for i in range(expected.size()):
        if int(slots[i]) != int(expected[i]):
            return false
    return true

func _check(cond: bool, msg: String) -> bool:
    if not cond:
        _fail(msg)
        return false
    return true

func _fail(msg: String) -> void:
    _failed = true
    print("PHASE2_WORLD_INPUT_FAIL: " + msg)
    quit(1)
