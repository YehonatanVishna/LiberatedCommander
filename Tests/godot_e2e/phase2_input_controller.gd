# SPDX-License-Identifier: GPL-3.0-or-later
extends SceneTree

var _failed: bool = false
var _step: int = 0
var _frame: int = 0
var _main: Node = null
var _sim: Node = null
var _ic: Node = null
var _catalog: Node = null
var _unloaded: Node = null
var _loaded: Node = null

func _initialize() -> void:
    var packed = load("res://scenes/Main.tscn")
    _main = packed.instantiate()
    root.add_child(_main)
    _sim = _main.get_node_or_null("SimRoot")
    _ic = _main.get_node_or_null("InputController")
    if _main == null or _sim == null or _ic == null:
        _fail("missing Main/SimRoot/InputController")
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
    if not _main.get_node_or_null("SelectionController"):
        _fail("missing SelectionController")
        return
    if not _main.get_node_or_null("CameraRig"):
        _fail("missing CameraRig")
        return
    if not _main.get_node_or_null("CameraRig/Camera3D"):
        _fail("missing Camera3D")
        return

    var ic_methods = [
        "configure_from_catalog", "is_configured", "get_seeded_action_count", "get_seeded_binding_count",
        "get_drag_tolerance_px", "get_drag_tolerance_ms", "get_drag_tolerance_3d", "get_double_click_ms",
        "get_prefer_selection_modifier", "get_default_use_alternate_mouse", "get_right_mouse_scroll_with_alternate_mouse",
        "classify_pointer", "set_input_mode", "get_input_mode", "is_modal_mode", "cancel_modal_mode",
        "route_pointer_action", "get_last_error",
    ]
    for method_name in ic_methods:
        if not _ic.has_method(method_name):
            _fail("InputController missing method " + method_name)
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

    # Initial defaults
    if _ic.is_configured():
        _fail("initial is_configured not false")
        return
    if int(_ic.get_seeded_action_count()) != 0:
        _fail("initial action count not 0")
        return
    if int(_ic.get_seeded_binding_count()) != 0:
        _fail("initial binding count not 0")
        return
    if int(_ic.get_drag_tolerance_px()) != 0:
        _fail("initial drag px not 0")
        return
    if int(_ic.get_drag_tolerance_ms()) != 0:
        _fail("initial drag ms not 0")
        return
    if int(_ic.get_drag_tolerance_3d()) != 0:
        _fail("initial drag 3d not 0")
        return
    if int(_ic.get_double_click_ms()) != 0:
        _fail("initial double click not 0")
        return
    if str(_ic.get_prefer_selection_modifier()) != "":
        _fail("initial prefer modifier not empty")
        return
    if _ic.get_default_use_alternate_mouse():
        _fail("initial alt mouse not false")
        return
    if _ic.get_right_mouse_scroll_with_alternate_mouse():
        _fail("initial scroll not false")
        return
    if str(_ic.get_input_mode()) != "Normal":
        _fail("initial mode not Normal")
        return
    if _ic.is_modal_mode():
        _fail("initial is_modal not false")
        return
    if str(_ic.get_last_error()) != "":
        _fail("initial last error not empty")
        return

    # Unconfigured
    if str(_ic.classify_pointer(0, 0, 0)) != "":
        _fail("unconfigured classify not empty")
        return
    if str(_ic.get_last_error()) != "input controller is not configured":
        _fail("unconfigured classify error")
        return
    if str(_ic.route_pointer_action(false, "Left", "Click")) != "":
        _fail("unconfigured route not empty")
        return
    if str(_ic.get_last_error()) != "input controller is not configured":
        _fail("unconfigured route error")
        return

    if InputMap.has_action("attack_move"):
        _fail("attack_move exists before configure")
        return

    # Failed configure with unloaded catalog
    if _ic.configure_from_catalog(_unloaded):
        _fail("configure unloaded returned true")
        return
    if str(_ic.get_last_error()) == "":
        _fail("configure unloaded no error")
        return
    if int(_ic.get_seeded_action_count()) != 0:
        _fail("action count changed on failed configure")
        return
    if int(_ic.get_seeded_binding_count()) != 0:
        _fail("binding count changed on failed configure")
        return
    if _ic.is_configured():
        _fail("configured after failed configure")
        return

    _step = 1

func _process(delta: float) -> bool:
    if _failed:
        return true
    if _step == 0:
        return false
    if _step == 1:
        # Configure loaded catalog
        if not _ic.configure_from_catalog(_loaded):
            _fail("configure_from_catalog(loaded) failed: " + str(_ic.get_last_error()))
            return true
        if int(_ic.get_seeded_action_count()) != 63:
            _fail("action count not 63")
            return true
        if int(_ic.get_seeded_binding_count()) != 66:
            _fail("binding count not 66")
            return true
        if int(_ic.get_drag_tolerance_px()) != 8:
            _fail("drag px not 8")
            return true
        if int(_ic.get_drag_tolerance_ms()) != 100:
            _fail("drag ms not 100")
            return true
        if int(_ic.get_drag_tolerance_3d()) != 12:
            _fail("drag 3d not 12")
            return true
        if int(_ic.get_double_click_ms()) != 500:
            _fail("double click not 500")
            return true
        if str(_ic.get_prefer_selection_modifier()) != "SHIFT":
            _fail("prefer modifier not SHIFT")
            return true
        if not _ic.get_default_use_alternate_mouse():
            _fail("default alt mouse not true")
            return true
        if not _ic.get_right_mouse_scroll_with_alternate_mouse():
            _fail("scroll not true")
            return true
        if str(_ic.get_last_error()) != "":
            _fail("error not empty after configure")
            return true

        # All 63 fixture action names exist in InputMap
        var expected_actions = [
            "attack_move", "bookmark_1_recall", "bookmark_1_save", "bookmark_2_recall", "bookmark_2_save",
            "bookmark_3_recall", "bookmark_3_save", "bookmark_4_recall", "bookmark_4_save", "camera_down",
            "camera_left", "camera_reset", "camera_right", "camera_rotate_left", "camera_rotate_right",
            "camera_up", "camera_zoom_in", "camera_zoom_out", "chat_all", "chat_allies", "evacuate",
            "force_attack", "group_0_add", "group_0_assign", "group_0_select", "group_1_add", "group_1_assign",
            "group_1_select", "group_2_add", "group_2_assign", "group_2_select", "group_3_add", "group_3_assign",
            "group_3_select", "group_4_add", "group_4_assign", "group_4_select", "group_5_add", "group_5_assign",
            "group_5_select", "group_6_add", "group_6_assign", "group_6_select", "group_7_add", "group_7_assign",
            "group_7_select", "group_8_add", "group_8_assign", "group_8_select", "group_9_add", "group_9_assign",
            "group_9_select", "guard", "idle_worker_next", "pause_menu", "scatter", "select_all_army",
            "select_builder_next", "select_matching", "stop", "toggle_hud", "view_command_center",
            "view_last_radar_event",
        ]
        for action_name in expected_actions:
            if not InputMap.has_action(action_name):
                _fail("InputMap missing action " + action_name)
                return true

        # Total events 66; 2 for three actions, 1 for others
        var total_events = 0
        for action_name in expected_actions:
            var n = InputMap.action_get_events(action_name).size()
            total_events += n
            if action_name in ["camera_zoom_in", "camera_zoom_out", "idle_worker_next"]:
                if n != 2:
                    _fail(action_name + " event count not 2")
                    return true
            else:
                if n != 1:
                    _fail(action_name + " event count not 1")
                    return true
        if total_events != 66:
            _fail("total events not 66")
            return true

        # Spot-check bindings
        if not _binding_ok("attack_move", 0, KEY_A, false, false, false, false):
            _fail("attack_move binding")
            return true
        if not _binding_ok("camera_zoom_in", 0, KEY_EQUAL, false, false, false, false):
            _fail("camera_zoom_in EQUAL")
            return true
        if not _binding_ok("camera_zoom_in", 1, KEY_PAGEUP, false, false, false, false):
            _fail("camera_zoom_in PAGEUP")
            return true
        if not _binding_ok("camera_zoom_out", 0, KEY_MINUS, false, false, false, false):
            _fail("camera_zoom_out MINUS")
            return true
        if not _binding_ok("camera_zoom_out", 1, KEY_PAGEDOWN, false, false, false, false):
            _fail("camera_zoom_out PAGEDOWN")
            return true
        if not _binding_ok("select_all_army", 0, KEY_A, true, false, false, false):
            _fail("select_all_army binding")
            return true
        if not _binding_ok("bookmark_1_save", 0, KEY_F5, false, true, false, false):
            _fail("bookmark_1_save binding")
            return true
        if not _binding_ok("group_3_assign", 0, KEY_3, true, false, false, false):
            _fail("group_3_assign binding")
            return true
        if not _binding_ok("group_3_add", 0, KEY_3, false, true, false, false):
            _fail("group_3_add binding")
            return true
        if not _binding_ok("group_3_select", 0, KEY_3, false, false, false, false):
            _fail("group_3_select binding")
            return true
        if not _binding_ok("idle_worker_next", 0, KEY_PERIOD, false, false, false, false):
            _fail("idle_worker_next PERIOD")
            return true
        if not _binding_ok("idle_worker_next", 1, KEY_I, true, false, false, false):
            _fail("idle_worker_next I")
            return true
        if not _binding_ok("pause_menu", 0, KEY_ESCAPE, false, false, false, false):
            _fail("pause_menu binding")
            return true
        if not _binding_ok("camera_down", 0, KEY_DOWN, false, false, false, false):
            _fail("camera_down binding")
            return true
        if not _binding_ok("camera_left", 0, KEY_LEFT, false, false, false, false):
            _fail("camera_left binding")
            return true
        if not _binding_ok("view_last_radar_event", 0, KEY_SPACE, false, false, false, false):
            _fail("view_last_radar_event binding")
            return true
        if not _binding_ok("toggle_hud", 0, KEY_F9, false, false, false, false):
            _fail("toggle_hud binding")
            return true
        if not _binding_ok("camera_reset", 0, KEY_HOME, false, false, false, false):
            _fail("camera_reset binding")
            return true
        if not _binding_ok("chat_all", 0, KEY_ENTER, false, false, false, false):
            _fail("chat_all binding")
            return true
        if not _binding_ok("camera_rotate_left", 0, KEY_Q, false, false, false, false):
            _fail("camera_rotate_left binding")
            return true
        if not _binding_ok("evacuate", 0, KEY_D, false, false, false, false):
            _fail("evacuate binding")
            return true
        if not _binding_ok("force_attack", 0, KEY_F, false, false, false, false):
            _fail("force_attack binding")
            return true
        if not _binding_ok("guard", 0, KEY_G, false, false, false, false):
            _fail("guard binding")
            return true
        if not _binding_ok("stop", 0, KEY_S, false, false, false, false):
            _fail("stop binding")
            return true
        if not _binding_ok("scatter", 0, KEY_X, false, false, false, false):
            _fail("scatter binding")
            return true
        if not _binding_ok("view_command_center", 0, KEY_H, false, false, false, false):
            _fail("view_command_center binding")
            return true
        if not _binding_ok("select_builder_next", 0, KEY_B, false, false, false, false):
            _fail("select_builder_next binding")
            return true
        if not _binding_ok("select_matching", 0, KEY_W, false, false, false, false):
            _fail("select_matching binding")
            return true

        # Idempotent reconfigure
        if not _ic.configure_from_catalog(_loaded):
            _fail("idempotent reconfigure failed")
            return true
        if int(_ic.get_seeded_action_count()) != 63:
            _fail("action count after reconfigure")
            return true
        if int(_ic.get_seeded_binding_count()) != 66:
            _fail("binding count after reconfigure")
            return true
        if InputMap.action_get_events("camera_zoom_in").size() != 2:
            _fail("camera_zoom_in count after reconfigure")
            return true
        if not _binding_ok("camera_zoom_in", 0, KEY_EQUAL, false, false, false, false):
            _fail("camera_zoom_in EQUAL after reconfigure")
            return true
        if not _binding_ok("camera_zoom_in", 1, KEY_PAGEUP, false, false, false, false):
            _fail("camera_zoom_in PAGEUP after reconfigure")
            return true

        # Failed reconfigure with unloaded catalog leaves state unchanged
        if _ic.configure_from_catalog(_unloaded):
            _fail("failed reconfigure returned true")
            return true
        if str(_ic.get_last_error()) == "":
            _fail("failed reconfigure no error")
            return true
        if int(_ic.get_seeded_action_count()) != 63:
            _fail("action count changed on failed reconfigure")
            return true
        if int(_ic.get_seeded_binding_count()) != 66:
            _fail("binding count changed on failed reconfigure")
            return true
        if int(_ic.get_drag_tolerance_px()) != 8:
            _fail("threshold changed on failed reconfigure")
            return true
        if int(_ic.get_drag_tolerance_ms()) != 100:
            _fail("threshold ms changed on failed reconfigure")
            return true
        if int(_ic.get_drag_tolerance_3d()) != 12:
            _fail("threshold 3d changed on failed reconfigure")
            return true
        if int(_ic.get_double_click_ms()) != 500:
            _fail("double click changed on failed reconfigure")
            return true
        if InputMap.action_get_events("camera_zoom_in").size() != 2:
            _fail("InputMap changed on failed reconfigure")
            return true
        if not _ic.configure_from_catalog(_loaded):
            _fail("valid reconfigure after failed failed")
            return true
        if str(_ic.get_last_error()) != "":
            _fail("error not cleared after valid reconfigure")
            return true

        # Pointer classification
        for click_case in [[0, 0, 0], [8, 0, 0], [0, 8, 100], [5, 6, 100]]:
            if str(_ic.classify_pointer(click_case[0], click_case[1], click_case[2])) != "Click":
                _fail("classify click " + str(click_case))
                return true
        for drag_case in [[8, 1, 0], [-8, -1, 50], [0, 0, 101], [7, 7, 100]]:
            if str(_ic.classify_pointer(drag_case[0], drag_case[1], drag_case[2])) != "Drag":
                _fail("classify drag " + str(drag_case))
                return true
        if str(_ic.classify_pointer(0, 0, -1)) != "":
            _fail("negative elapsed not empty")
            return true
        if str(_ic.get_last_error()) != "negative elapsed time":
            _fail("negative elapsed error")
            return true
        if str(_ic.classify_pointer(0, 0, 0)) != "Click":
            _fail("valid classify after negative")
            return true
        if str(_ic.get_last_error()) != "":
            _fail("error not cleared after valid classify")
            return true

        # Mode
        if str(_ic.get_input_mode()) != "Normal":
            _fail("mode not Normal before mode tests")
            return true
        if _ic.is_modal_mode():
            _fail("is_modal true before mode tests")
            return true
        if not _ic.set_input_mode("Placement"):
            _fail("set_input_mode Placement")
            return true
        if str(_ic.get_input_mode()) != "Placement":
            _fail("mode not Placement")
            return true
        if not _ic.is_modal_mode():
            _fail("is_modal not true")
            return true
        if _ic.set_input_mode("Bogus"):
            _fail("set_input_mode Bogus returned true")
            return true
        if str(_ic.get_last_error()) != "invalid input mode":
            _fail("invalid mode error")
            return true
        if str(_ic.get_input_mode()) != "Placement":
            _fail("mode changed on invalid")
            return true
        if not _ic.cancel_modal_mode():
            _fail("cancel_modal_mode")
            return true
        if str(_ic.get_input_mode()) != "Normal":
            _fail("mode not Normal after cancel")
            return true
        if _ic.is_modal_mode():
            _fail("is_modal true after cancel")
            return true
        if str(_ic.get_last_error()) != "":
            _fail("error not cleared after cancel")
            return true
        if not _ic.set_input_mode("TargetPower"):
            _fail("set_input_mode TargetPower")
            return true
        if not _ic.set_input_mode("Normal"):
            _fail("set_input_mode Normal")
            return true

        # Routing under fixture flags (alternate=true, scroll=true)
        if not _ic.set_input_mode("Normal"):
            _fail("set Normal for routing")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Click")) != "SelectWorld":
            _fail("Normal Left Click")
            return true
        if str(_ic.route_pointer_action(false, "Right", "Click")) != "ContextOrder":
            _fail("Normal Right Click")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Drag")) != "BoxSelect":
            _fail("Normal Left Drag")
            return true
        if str(_ic.route_pointer_action(false, "Right", "Drag")) != "CameraScroll":
            _fail("Normal Right Drag")
            return true
        if str(_ic.route_pointer_action(true, "Left", "Click")) != "Gui":
            _fail("Normal gui Left Click")
            return true
        if str(_ic.route_pointer_action(true, "Right", "Click")) != "Gui":
            _fail("Normal gui Right Click")
            return true
        if str(_ic.route_pointer_action(true, "Left", "Drag")) != "Gui":
            _fail("Normal gui Left Drag")
            return true
        if str(_ic.route_pointer_action(true, "Right", "Drag")) != "Gui":
            _fail("Normal gui Right Drag")
            return true

        if not _ic.set_input_mode("Placement"):
            _fail("set Placement for routing")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Click")) != "ModalConfirm":
            _fail("Placement Left Click")
            return true
        if str(_ic.route_pointer_action(false, "Right", "Click")) != "ModalCancel":
            _fail("Placement Right Click")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Drag")) != "None":
            _fail("Placement Left Drag")
            return true
        if str(_ic.route_pointer_action(false, "Right", "Drag")) != "CameraScroll":
            _fail("Placement Right Drag")
            return true
        if str(_ic.route_pointer_action(true, "Left", "Click")) != "Gui":
            _fail("Placement gui Left Click")
            return true
        if str(_ic.route_pointer_action(true, "Right", "Drag")) != "Gui":
            _fail("Placement gui Right Drag")
            return true

        if not _ic.set_input_mode("TargetPower"):
            _fail("set TargetPower for routing")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Click")) != "ModalConfirm":
            _fail("TargetPower Left Click")
            return true
        if str(_ic.route_pointer_action(false, "Right", "Click")) != "ModalCancel":
            _fail("TargetPower Right Click")
            return true
        if str(_ic.route_pointer_action(true, "Left", "Drag")) != "Gui":
            _fail("TargetPower gui Left Drag")
            return true

        if not _ic.set_input_mode("Normal"):
            _fail("restore Normal after routing")
            return true

        # Invalid button/gesture
        if str(_ic.route_pointer_action(false, "Middle", "Click")) != "":
            _fail("invalid button not empty")
            return true
        if str(_ic.get_last_error()) != "invalid pointer button":
            _fail("invalid button error")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Hold")) != "":
            _fail("invalid gesture not empty")
            return true
        if str(_ic.get_last_error()) != "invalid pointer gesture":
            _fail("invalid gesture error")
            return true
        if str(_ic.route_pointer_action(false, "Left", "Click")) != "SelectWorld":
            _fail("valid route after invalid")
            return true
        if str(_ic.get_last_error()) != "":
            _fail("error not cleared after valid route")
            return true

        # Cleanup
        if is_instance_valid(_unloaded):
            _unloaded.queue_free()
        if is_instance_valid(_loaded):
            _loaded.queue_free()
        if is_instance_valid(_main):
            _main.queue_free()
        _step = 2
        _frame = 0
        return false

    elif _step == 2:
        _frame += 1
        if _frame < 3:
            return false
        print("PHASE2_INPUT_CONTROLLER_PASS: input seeding, click/drag thresholds, and pointer routing verified")
        quit(0)
        return true

    return false

func _binding_ok(action: String, idx: int, key: int, ctrl: bool, shift: bool, alt: bool, meta: bool) -> bool:
    var evs = InputMap.action_get_events(action)
    if idx >= evs.size():
        return false
    var ev = evs[idx]
    if ev == null or not (ev is InputEventKey):
        return false
    if int(ev.keycode) != key:
        return false
    if bool(ev.ctrl_pressed) != ctrl:
        return false
    if bool(ev.shift_pressed) != shift:
        return false
    if bool(ev.alt_pressed) != alt:
        return false
    if bool(ev.meta_pressed) != meta:
        return false
    return true

func _check(cond: bool, msg: String) -> bool:
    if not cond:
        _fail(msg)
        return false
    return true

func _fail(msg: String) -> void:
    _failed = true
    print("PHASE2_INPUT_CONTROLLER_FAIL: " + msg)
    quit(1)
