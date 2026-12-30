# SPDX-License-Identifier: GPL-3.0-or-later
# Headless Godot gate for the Phase 2 CameraRig constants, terrain clamping,
# pan/zoom/rotate/reset operations, and error guards.

extends SceneTree

var _failed: bool = false
var _main: Node = null
# Untyped (Variant) so GDExtension method calls use dynamic dispatch.
var _rig = null
var _catalog = null
var _solo = null
var _unloaded = null
var _step: int = 0
var _frame: int = 0

func _fail(msg: String) -> bool:
	if not _failed:
		_failed = true
		print("PHASE2_CAMERA_FAIL: ", msg)
		quit(1)
	return true

func _expect_true(condition: bool, label: String) -> bool:
	if not condition:
		_fail(label)
		return false
	return true

func _expect_scalar(actual: float, expected: float, label: String) -> bool:
	if not (absf(actual - expected) <= 0.001):
		_fail("%s: expected %.6f got %.6f" % [label, expected, actual])
		return false
	return true

func _expect_vec3(actual: Vector3, expected: Vector3, tolerance: float, label: String) -> bool:
	if not (absf(actual.x - expected.x) <= tolerance and absf(actual.y - expected.y) <= tolerance and absf(actual.z - expected.z) <= tolerance):
		_fail("%s: expected %s got %s (tol %.4f)" % [label, str(expected), str(actual), tolerance])
		return false
	return true

func _expect_forward(cam: Camera3D, target: Vector3, label: String) -> bool:
	var forward: Vector3 = (-cam.global_transform.basis.z).normalized()
	var to_target: Vector3 = (target - cam.global_transform.origin).normalized()
	var dot_value: float = forward.dot(to_target)
	if not (dot_value > 0.9999):
		_fail("%s: forward dot %.6f <= 0.9999" % [label, dot_value])
		return false
	return true

func _queue_free_if_valid(node) -> void:
	if node != null and is_instance_valid(node):
		node.queue_free()

func _initialize() -> void:
	var packed = load("res://scenes/Main.tscn")
	if packed == null or not (packed is PackedScene):
		_fail("Could not load res://scenes/Main.tscn as PackedScene")
		return
	_main = packed.instantiate()
	if _main == null:
		_fail("Main.tscn instantiate() returned null")
		return
	get_root().add_child(_main)
	_rig = _main.get_node_or_null("CameraRig")
	if _rig == null:
		_fail("CameraRig node missing from Main scene")
		return
	if _main.get_node_or_null("SimRoot") == null:
		_fail("SimRoot node missing from Main scene")
		return
	if _main.get_node_or_null("StatusLabel") == null:
		_fail("StatusLabel node missing from Main scene")
		return
	var catalog_obj = ClassDB.instantiate("DataCatalog")
	if catalog_obj == null:
		_fail("DataCatalog native class not registered")
		return
	_catalog = catalog_obj
	get_root().add_child(_catalog)
	var loaded: bool = _catalog.load_data("res://data")
	if not loaded:
		_fail("DataCatalog.load_data failed: " + str(_catalog.get_last_error()))
		return
	_step = 1

func _process(_delta: float) -> bool:
	if _failed:
		return true
	if _step == 0:
		return false
	_frame += 1

	if _step == 1:
		if _frame < 1:
			return false
		if not _expect_true(_rig != null and is_instance_valid(_rig), "CameraRig node became invalid"):
			return true
		var methods := [
			"configure_from_catalog",
			"set_map_from_catalog",
			"reset_camera",
			"set_pivot",
			"pan",
			"zoom_by_notches",
			"rotate_yaw",
			"rotate_pitch",
			"get_pivot_x",
			"get_pivot_y",
			"get_ground_z",
			"get_yaw_deg",
			"get_pitch_deg",
			"get_height",
			"get_fov_deg",
			"get_min_height",
			"get_max_height",
			"get_pitch_min_deg",
			"get_pitch_max_deg",
			"get_wheel_zoom_step",
			"get_edge_scroll_px",
			"get_last_error",
			"has_map",
		]
		for method_name in methods:
			if not _rig.has_method(method_name):
				return _fail("CameraRig missing Rust method " + method_name)

		if not _expect_true(_rig.get_node_or_null("Camera3D") is Camera3D, "Camera3D child missing under CameraRig"):
			return true
		var cam: Camera3D = _rig.get_node_or_null("Camera3D") as Camera3D
		if cam == null:
			return _fail("Camera3D child could not be cast to Camera3D")
		if not _expect_true(cam.current, "Camera3D child must be current"):
			return true
		if not _expect_true(_rig.find_children("*", "Camera3D", true, false).size() == 1, "CameraRig must have exactly one Camera3D child"):
			return true
		if not _expect_scalar(float(_rig.get_fov_deg()), 50.0, "default fov"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 380.0, "default height"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "default yaw"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_deg()), 37.5, "default pitch"):
			return true
		if not _expect_scalar(float(_rig.get_min_height()), 120.0, "default min height"):
			return true
		if not _expect_scalar(float(_rig.get_max_height()), 380.0, "default max height"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_min_deg()), 0.1, "default pitch min"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_max_deg()), 89.9, "default pitch max"):
			return true
		if not _expect_scalar(float(_rig.get_wheel_zoom_step()), 10.0, "default wheel zoom step"):
			return true
		if not _expect_true(int(_rig.get_edge_scroll_px()) == 3, "default edge scroll px"):
			return true
		if not _expect_true(not bool(_rig.has_map()), "default has_map must be false"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 0.0, "default ground_z"):
			return true
		if not _expect_scalar(float(cam.fov), 50.0, "default camera fov"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(0.0, 380.0, 495.22564167965817), 0.01, "default camera position"):
			return true
		if not _expect_forward(cam, Vector3(0.0, 0.0, 0.0), "default camera forward"):
			return true

		if not _expect_true(bool(_rig.configure_from_catalog(_catalog)), "configure_from_catalog failed"):
			return true
		if not _expect_true(str(_rig.get_last_error()).is_empty(), "configure_from_catalog left error"):
			return true
		if not _expect_scalar(float(_rig.get_fov_deg()), 50.0, "configured fov"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 380.0, "configured height"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "configured yaw"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_deg()), 37.5, "configured pitch"):
			return true
		if not _expect_scalar(float(_rig.get_min_height()), 120.0, "configured min height"):
			return true
		if not _expect_scalar(float(_rig.get_max_height()), 380.0, "configured max height"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_min_deg()), 0.1, "configured pitch min"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_max_deg()), 89.9, "configured pitch max"):
			return true
		if not _expect_scalar(float(_rig.get_wheel_zoom_step()), 10.0, "configured wheel zoom step"):
			return true
		if not _expect_true(int(_rig.get_edge_scroll_px()) == 3, "configured edge scroll px"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 0.0, "configured ground_z"):
			return true
		if not _expect_true(not bool(_rig.has_map()), "configured has_map must be false"):
			return true

		if not _expect_true(bool(_rig.set_map_from_catalog(_catalog, "dustbowl_valley")), "set_map_from_catalog failed"):
			return true
		if not _expect_true(str(_rig.get_last_error()).is_empty(), "set_map_from_catalog left error"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 800.0, "map pivot x"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 800.0, "map pivot y"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 30.0, "map ground_z"):
			return true
		if not _expect_true(bool(_rig.has_map()), "map has_map must be true"):
			return true
		var map_pose: Vector3 = Vector3(800.0, 410.0, -304.77435832034183)
		if not _expect_vec3(cam.global_transform.origin, map_pose, 0.01, "map camera position"):
			return true
		if not _expect_forward(cam, Vector3(800.0, 30.0, -800.0), "map camera forward"):
			return true
		if not _expect_scalar(float(cam.fov), 50.0, "map camera fov"):
			return true

		if not _expect_true(bool(_rig.rotate_yaw(90.0)), "rotate_yaw(90) failed"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 90.0, "yaw 90"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(304.77435832034183, 410.0, -800.0), 0.01, "yaw 90 camera position"):
			return true
		if not _expect_forward(cam, Vector3(800.0, 30.0, -800.0), "yaw 90 camera forward"):
			return true

		if not _expect_true(bool(_rig.rotate_yaw(-450.0)), "rotate_yaw(-450) failed"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "yaw after -450"):
			return true
		if not _expect_vec3(cam.global_transform.origin, map_pose, 0.01, "yaw 0 camera position"):
			return true

		if not _expect_true(bool(_rig.rotate_pitch(1000.0)), "rotate_pitch(1000) failed"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_deg()), 89.9, "pitch max clamp"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(800.0, 410.0, -799.3367742108082), 0.01, "pitch 89.9 camera position"):
			return true

		if not _expect_true(bool(_rig.rotate_pitch(-1000.0)), "rotate_pitch(-1000) failed"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_deg()), 0.1, "pitch min clamp"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(800.0, 410.0, 216923.74107462933), 1.0, "pitch 0.1 camera position"):
			return true

		if not _expect_true(bool(_rig.reset_camera()), "reset_camera failed"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "reset yaw"):
			return true
		if not _expect_scalar(float(_rig.get_pitch_deg()), 37.5, "reset pitch"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 380.0, "reset height"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 800.0, "reset pivot x"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 800.0, "reset pivot y"):
			return true
		if not _expect_vec3(cam.global_transform.origin, map_pose, 0.01, "reset camera position"):
			return true

		if not _expect_true(bool(_rig.zoom_by_notches(1)), "zoom_by_notches(1) failed"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 370.0, "zoom 1 height"):
			return true
		if not _expect_scalar(cam.global_transform.origin.y, 400.0, "zoom 1 camera y"):
			return true
		if not _expect_true(bool(_rig.zoom_by_notches(100)), "zoom_by_notches(100) failed"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 120.0, "zoom 100 height"):
			return true
		if not _expect_scalar(cam.global_transform.origin.y, 150.0, "zoom 100 camera y"):
			return true
		if not _expect_true(bool(_rig.zoom_by_notches(-100)), "zoom_by_notches(-100) failed"):
			return true
		if not _expect_scalar(float(_rig.get_height()), 380.0, "zoom back height"):
			return true
		if not _expect_scalar(cam.global_transform.origin.y, 410.0, "zoom back camera y"):
			return true
		if not _expect_scalar(float(cam.fov), 50.0, "zoom camera fov"):
			return true

		if not _expect_true(bool(_rig.set_pivot(-100.0, 99999.0)), "set_pivot clamp failed"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 0.0, "clamped pivot x"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1600.0, "clamped pivot y"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 52.5, "clamped ground_z"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(0.0, 432.5, -1104.7743583203418), 0.01, "clamped camera position"):
			return true

		if not _expect_true(bool(_rig.pan(50.0, -75.0)), "pan failed"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "pan pivot x"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "pan pivot y"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 44.0625, "pan ground_z"):
			return true
		if not _expect_vec3(cam.global_transform.origin, Vector3(50.0, 424.0625, -1029.7743583203418), 0.01, "pan camera position"):
			return true

		if not _expect_true(not bool(_rig.set_pivot(NAN, 0.0)), "set_pivot(NAN) must fail"):
			return true
		if not _expect_true(not str(_rig.get_last_error()).is_empty(), "set_pivot(NAN) must set error"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "pivot x after NAN"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "pivot y after NAN"):
			return true

		if not _expect_true(not bool(_rig.rotate_yaw(INF)), "rotate_yaw(INF) must fail"):
			return true
		if not _expect_true(not str(_rig.get_last_error()).is_empty(), "rotate_yaw(INF) must set error"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "pivot x after INF yaw"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "pivot y after INF yaw"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "yaw after INF yaw"):
			return true

		if not _expect_true(not bool(_rig.pan(0.0, -INF)), "pan(-INF) must fail"):
			return true
		if not _expect_true(not str(_rig.get_last_error()).is_empty(), "pan(-INF) must set error"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "pivot x after -INF pan"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "pivot y after -INF pan"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 44.0625, "ground_z after -INF pan"):
			return true

		if not _expect_true(not bool(_rig.set_map_from_catalog(_catalog, "missing_map")), "missing map must fail"):
			return true
		if not _expect_true(not str(_rig.get_last_error()).is_empty(), "missing map must set error"):
			return true
		if not _expect_true(bool(_rig.has_map()), "missing map must keep has_map"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "pivot x after missing map"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "pivot y after missing map"):
			return true
		if not _expect_scalar(float(_rig.get_ground_z()), 44.0625, "ground_z after missing map"):
			return true

		if not _expect_true(bool(_rig.rotate_yaw(1.0)), "rotate_yaw(1) must clear error"):
			return true
		if not _expect_true(str(_rig.get_last_error()).is_empty(), "rotate_yaw(1) must clear last_error"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 1.0, "yaw after 1 degree"):
			return true
		if not _expect_true(bool(_rig.rotate_yaw(-1.0)), "rotate_yaw(-1) failed"):
			return true
		if not _expect_scalar(float(_rig.get_yaw_deg()), 0.0, "yaw after rotate back"):
			return true

		var solo_obj = ClassDB.instantiate("CameraRig")
		if solo_obj == null:
			return _fail("CameraRig native class not registered")
		_solo = solo_obj
		_solo.name = "SoloCameraRig"
		get_root().add_child(_solo)
		_step = 2
		_frame = 0
		return false

	if _step == 2:
		if _frame < 2:
			return false
		if not _expect_true(_solo.get_node_or_null("Camera3D") is Camera3D, "standalone CameraRig missing Camera3D child"):
			return true
		var solo_cam: Camera3D = _solo.get_node_or_null("Camera3D") as Camera3D
		if solo_cam == null:
			return _fail("standalone Camera3D child could not be cast to Camera3D")
		if not _expect_true(solo_cam.current, "standalone Camera3D child must be current"):
			return true
		if not _expect_true(_solo.find_children("*", "Camera3D", true, false).size() == 1, "standalone CameraRig must have exactly one Camera3D child"):
			return true
		if not _expect_true(bool(_solo.configure_from_catalog(_catalog)), "standalone configure_from_catalog failed"):
			return true
		if not _expect_true(bool(_solo.set_map_from_catalog(_catalog, "dustbowl_valley")), "standalone set_map_from_catalog failed"):
			return true
		if not _expect_scalar(float(_solo.get_ground_z()), 30.0, "standalone ground_z"):
			return true
		var unloaded_obj = ClassDB.instantiate("DataCatalog")
		if unloaded_obj == null:
			return _fail("DataCatalog native class not registered for unloaded check")
		_unloaded = unloaded_obj
		get_root().add_child(_unloaded)
		if not _expect_true(not bool(_rig.configure_from_catalog(_unloaded)), "unloaded catalog must fail"):
			return true
		if not _expect_true(not str(_rig.get_last_error()).is_empty(), "unloaded catalog must set error"):
			return true
		if not _expect_scalar(float(_rig.get_fov_deg()), 50.0, "rig fov after unloaded catalog"):
			return true
		if not _expect_true(bool(_rig.has_map()), "rig has_map after unloaded catalog"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_x()), 50.0, "rig pivot x after unloaded catalog"):
			return true
		if not _expect_scalar(float(_rig.get_pivot_y()), 1525.0, "rig pivot y after unloaded catalog"):
			return true
		_queue_free_if_valid(_unloaded)
		_queue_free_if_valid(_solo)
		_queue_free_if_valid(_catalog)
		_queue_free_if_valid(_main)
		_step = 3
		_frame = 0
		return false

	if _step == 3:
		if _frame < 3:
			return false
		print("PHASE2_CAMERA_PASS: camera rig constants, 2D map clamp/terrain, pan/zoom/rotate/reset, and error guards verified")
		quit(0)
		return true

	return false
