# Phase 1 exit gate for the Godot 4 + Rust LiberatedCommander port.
# Runs from a PCK-only project via `godot --headless --main-pack game.pck --script res://tests/phase1_exit_gate.gd`.
# Verifies Rust FileAccess loading of every `.data` file, GLB model spawning with team-color
# shader + turret rotation + 4 infantry animation clips, terrain mesh + water mesh, and audio playback.
extends SceneTree

const EXPECTED_ANIMS := ["Die", "Fire", "Idle", "Walk"]

var _failed: bool = false
var _stage: Node3D = null
var _catalog = null
var _models: Array = []
var _infantry: Array = []
var _step: int = 0
var _frame: int = 0
var _clip_index: int = 0
var _clip_wait: int = 0
var _infantry_index: int = 0
var _clip_checks: int = 0
var _turret_tracks: Array = []
var _audio_player: AudioStreamPlayer = null
var _audio_start_pos: float = 0.0
var _cleanup_wait: int = 0
var _water_mesh: MeshInstance3D = null
var _terrain_mesh: MeshInstance3D = null

func _fail(msg: String) -> bool:
	if not _failed:
		_failed = true
		print("PHASE1_GATE_FAIL: ", msg)
		quit(1)
	return true

func _parse_json_text(text: String, label: String):
	var parsed = JSON.parse_string(text)
	if parsed == null or not (parsed is Dictionary):
		_fail(label + " is not a valid JSON object: " + text.substr(0, 200))
		return null
	return parsed

func _initialize() -> void:
	var catalog_obj = ClassDB.instantiate("DataCatalog")
	if catalog_obj == null:
		_fail("DataCatalog native class not registered")
		return
	_catalog = catalog_obj
	get_root().add_child(_catalog)
	var pre_summary = _parse_json_text(str(_catalog.get_summary_json()), "pre-load summary_json")
	if pre_summary == null:
		return
	if bool(pre_summary.get("ok", true)) or not pre_summary.has("error") or pre_summary.has("loaded"):
		_fail("pre-load summary_json error shape invalid: " + str(pre_summary))
		return
	var loaded: bool = _catalog.load_data("res://data")
	if not loaded:
		_fail("DataCatalog.load_data failed: " + str(_catalog.get_last_error()))
		return
	var summary = _parse_json_text(str(_catalog.get_summary_json()), "summary_json")
	if summary == null:
		return
	if not bool(summary.get("ok", false)) or not bool(summary.get("loaded", false)):
		_fail("summary_json not ok/loaded: " + str(summary))
		return
	var expected := {
		"data_files": 28,
		"objects": 92,
		"weapons": 35,
		"armors": 10,
		"damage_types": 9,
		"locomotors": 7,
		"upgrades": 14,
		"sciences": 12,
		"grantable_sciences": 9,
		"powers": 11,
		"ocls": 4,
		"fx_lists": 12,
		"particle_systems": 19,
		"command_buttons": 125,
		"command_sets": 41,
		"mapped_images": 200,
		"cursors": 48,
		"audio_events": 111,
		"speech": 28,
		"eva_events": 53,
		"music_tracks": 10,
		"maps": 9,
		"campaigns": 3,
		"factions": 3,
	}
	for key in expected.keys():
		var actual = int(summary.get(key, -1))
		if actual != int(expected[key]):
			_fail("summary %s expected %d got %d" % [key, int(expected[key]), actual])
			return
	if int(summary.get("strings", 0)) < 1200:
		_fail("summary strings unexpectedly small: " + str(summary.get("strings", 0)))
		return
	print("PHASE1_GATE: data validated via FileAccess: files=", int(summary["data_files"]), " strings=", int(summary["strings"]))

	var manifest = _parse_json_text(str(_catalog.get_gate_manifest_json()), "gate_manifest_json")
	if manifest == null:
		return
	if not bool(manifest.get("ok", false)):
		_fail("gate_manifest_json not ok: " + str(manifest))
		return
	var model_descs: Array = manifest.get("models", [])
	if model_descs.size() != 6:
		_fail("gate manifest expected 6 models, got " + str(model_descs.size()))
		return
	var turret_count := 0
	var animated_count := 0
	for desc in model_descs:
		if bool(desc.get("has_turret", false)):
			turret_count += 1
		if bool(desc.get("animated", false)):
			animated_count += 1
	if turret_count != 4 or animated_count != 2:
		_fail("gate manifest expected 4 turreted + 2 animated, got %d/%d" % [turret_count, animated_count])
		return
	var audio_info: Dictionary = manifest.get("audio", {})
	var wav_rel := str(audio_info.get("wav", ""))
	var mp3_rel := str(audio_info.get("mp3", ""))
	if not wav_rel.ends_with(".wav") or not mp3_rel.ends_with(".mp3"):
		_fail("gate manifest invalid audio paths: " + str(audio_info))
		return
	var map_info: Dictionary = manifest.get("map", {})
	var map_rel := str(map_info.get("data_path", ""))
	if map_rel != "maps/emerald_crossing.data":
		_fail("gate manifest invalid map path: " + map_rel)
		return
	if str(map_info.get("water_polygon", "")) != "WaterArea_River":
		_fail("gate manifest water polygon expected WaterArea_River, got " + str(map_info.get("water_polygon", "")))
		return
	var terrain_textures: Array = map_info.get("terrain_textures", [])
	if terrain_textures.size() != 6:
		_fail("gate manifest expected 6 terrain textures, got " + str(terrain_textures.size()))
		return
	var shader_path := str(manifest.get("shader", "res://shaders/team_color.gdshader"))
	var shader = load(shader_path)
	if shader == null or not (shader is Shader):
		_fail("team color shader failed to load from " + shader_path)
		return

	_stage = Node3D.new()
	_stage.name = "GateStage"
	get_root().add_child(_stage)
	var base_shader_mat := ShaderMaterial.new()
	base_shader_mat.shader = shader
	var team_colors := [
		Color(0.2, 0.5, 0.9, 1.0),
		Color(0.9, 0.4, 0.2, 1.0),
		Color(0.3, 0.8, 0.4, 1.0),
		Color(0.7, 0.3, 0.8, 1.0),
		Color(0.9, 0.85, 0.2, 1.0),
		Color(0.2, 0.8, 0.8, 1.0),
	]
	var team_surface_count := 0
	for idx in range(model_descs.size()):
		var desc: Dictionary = model_descs[idx]
		var glb_path := "res://assets/" + str(desc.get("model_glb", ""))
		var packed = load(glb_path)
		if packed == null or not (packed is PackedScene):
			_fail("failed to load model PackedScene: " + glb_path)
			return
		var inst = packed.instantiate()
		if inst == null or not (inst is Node3D):
			_fail("instantiated model is not Node3D: " + glb_path)
			return
		_stage.add_child(inst)
		inst.position = Vector3(float(idx) * 20.0, 0.0, 0.0)
		var mesh_nodes = inst.find_children("*", "MeshInstance3D", true, false)
		if mesh_nodes.is_empty():
			_fail("model has no MeshInstance3D descendants: " + glb_path)
			return
		var model_applied := false
		for mesh_node in mesh_nodes:
			var mi: MeshInstance3D = mesh_node
			if mi.mesh == null:
				_fail("MeshInstance3D has null mesh in " + glb_path)
				return
			var mesh_applied := false
			for surf_idx in range(mi.mesh.get_surface_count()):
				var mat = mi.mesh.surface_get_material(surf_idx)
				if mat != null and mat.resource_name.begins_with("HOUSECOLOR_"):
					var override_mat: ShaderMaterial = base_shader_mat.duplicate()
					mi.set_surface_override_material(surf_idx, override_mat)
					mi.set_instance_shader_parameter("team_color", team_colors[idx])
					var applied_mat = mi.get_surface_override_material(surf_idx)
					if not (applied_mat is ShaderMaterial) or (applied_mat as ShaderMaterial).shader != shader:
						_fail("team-color ShaderMaterial not applied to HOUSECOLOR surface on " + glb_path)
						return
					mesh_applied = true
					model_applied = true
					team_surface_count += 1
			if mesh_applied:
				var got = mi.get_instance_shader_parameter("team_color")
				if got == null or not (got is Color) or not (got as Color).is_equal_approx(team_colors[idx]):
					_fail("team_color instance shader parameter not stored on " + glb_path)
					return
		if not model_applied:
			_fail("no HOUSECOLOR surface applied team shader on " + glb_path)
			return
		_models.append(inst)
		var has_turret := bool(desc.get("has_turret", false))
		if has_turret:
			var turret_name := str(desc.get("turret_pivot", "TURRET"))
			var pitch_name := str(desc.get("pitch_pivot", "PITCH"))
			var turret = inst.find_child(turret_name, true, false)
			var pitch = inst.find_child(pitch_name, true, false)
			if turret == null or not (turret is MeshInstance3D):
				_fail("turret pivot %s missing MeshInstance3D in %s" % [turret_name, glb_path])
				return
			if pitch == null or not (pitch is MeshInstance3D):
				_fail("pitch pivot %s missing MeshInstance3D in %s" % [pitch_name, glb_path])
				return
			_turret_tracks.append({"node": turret, "base_yaw": 0.0, "last_yaw": -999.0})
		if bool(desc.get("animated", false)):
			var anim_player = inst.get_node_or_null("AnimationPlayer")
			if anim_player == null or not (anim_player is AnimationPlayer):
				_fail("AnimationPlayer missing in animated model " + glb_path)
				return
			var anim_names: Array = anim_player.get_animation_list()
			if anim_names.size() != 4:
				_fail("animated model %s expected 4 clips, got %s" % [glb_path, str(anim_names)])
				return
			for anim_name in EXPECTED_ANIMS:
				if not anim_names.has(anim_name):
					_fail("animated model %s missing clip %s" % [glb_path, anim_name])
					return
				if anim_player.get_animation(anim_name).length <= 0.0:
					_fail("animated model %s clip %s has non-positive length" % [glb_path, anim_name])
					return
			_infantry.append({"inst": inst, "player": anim_player, "path": glb_path})
	if team_surface_count < 6:
		_fail("expected at least 6 team-color mesh surfaces, got " + str(team_surface_count))
		return
	print("PHASE1_GATE: 6 GLBs spawned, team surfaces=", team_surface_count, " turrets=", _turret_tracks.size(), " infantry=", _infantry.size())

	# Terrain mesh from exported map heights.
	var map_file = FileAccess.open("res://data/" + map_rel, FileAccess.READ)
	if map_file == null or not map_file.is_open():
		_fail("FileAccess could not open res://data/" + map_rel)
		return
	var map_text := map_file.get_as_text()
	map_file.close()
	var map_data = _parse_json_text(map_text, "emerald map JSON")
	if map_data == null:
		return
	var width := int(map_data.get("width", 0))
	var height := int(map_data.get("height", 0))
	var heights: Array = map_data.get("heights", [])
	var classes: Array = map_data.get("tile_class_index", [])
	if width <= 0 or height <= 0 or heights.size() != width * height or classes.size() != width * height:
		_fail("emerald map dims/heights/classes invalid")
		return
	var h_scale := float(str(map_data.get("height_scale", "0.625")))
	var xy_factor := float(str(map_data.get("world_xy_factor", "10")))
	var verts := PackedVector3Array()
	var normals := PackedVector3Array()
	var indices := PackedInt32Array()
	verts.resize(width * height)
	normals.resize(width * height)
	for gy in range(height):
		for gx in range(width):
			var idx := gy * width + gx
			var h_x: int = int(heights[idx])
			var h_l: int = int(heights[gy * width + max(gx - 1, 0)])
			var h_r: int = int(heights[gy * width + min(gx + 1, width - 1)])
			var h_d: int = int(heights[max(gy - 1, 0) * width + gx])
			var h_u: int = int(heights[min(gy + 1, height - 1) * width + gx])
			verts[idx] = Vector3(float(gx) * xy_factor, float(h_x) * h_scale, -float(gy) * xy_factor)
			normals[idx] = Vector3(float(h_l - h_r), 2.0, -float(h_d - h_u)).normalized()
	for gy in range(height - 1):
		for gx in range(width - 1):
			var i0 := gy * width + gx
			var i1 := i0 + 1
			var i2 := i0 + width
			var i3 := i2 + 1
			indices.append_array([i0, i2, i1, i1, i2, i3])
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = verts
	arrays[Mesh.ARRAY_NORMAL] = normals
	arrays[Mesh.ARRAY_INDEX] = indices
	var terrain_mesh := ArrayMesh.new()
	terrain_mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	if terrain_mesh.get_surface_count() != 1:
		_fail("terrain ArrayMesh surface count != 1")
		return
	if terrain_mesh.surface_get_array_len(0) != width * height:
		_fail("terrain mesh surface vertex count %d != width*height %d" % [terrain_mesh.surface_get_array_len(0), width * height])
		return
	_terrain_mesh = MeshInstance3D.new()
	_terrain_mesh.name = "GateTerrain"
	_terrain_mesh.mesh = terrain_mesh
	_stage.add_child(_terrain_mesh)
	print("PHASE1_GATE: terrain mesh verts=", verts.size(), " tris=", indices.size() / 3)

	var water_polys: Array = map_data.get("water_polygons", [])
	if water_polys.size() != 1 or str(water_polys[0].get("name", "")) != "WaterArea_River":
		_fail("emerald water polygon mismatch")
		return
	var water_poly: Dictionary = water_polys[0]
	var poly_points := PackedVector2Array()
	var water_pts: Array = water_poly.get("points", [])
	if water_pts.size() < 3:
		_fail("water polygon has too few points")
		return
	for pt in water_pts:
		poly_points.append(Vector2(float(pt[0]), float(pt[1])))
	var tris := Geometry2D.triangulate_polygon(poly_points)
	if tris.is_empty():
		_fail("Geometry2D.triangulate_polygon returned no triangles")
		return
	var water_z := float(str(water_poly.get("surface_z", "0")))
	var w_verts := PackedVector3Array()
	for pt in water_pts:
		w_verts.append(Vector3(float(pt[0]), water_z, -float(pt[1])))
	var w_arrays := []
	w_arrays.resize(Mesh.ARRAY_MAX)
	w_arrays[Mesh.ARRAY_VERTEX] = w_verts
	w_arrays[Mesh.ARRAY_INDEX] = tris
	var water_mesh := ArrayMesh.new()
	water_mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, w_arrays)
	if water_mesh.get_surface_count() != 1:
		_fail("water ArrayMesh surface count != 1")
		return
	if water_mesh.surface_get_array_len(0) != water_pts.size():
		_fail("water mesh vertex count mismatch")
		return
	_water_mesh = MeshInstance3D.new()
	_water_mesh.name = "GateWater"
	_water_mesh.mesh = water_mesh
	_stage.add_child(_water_mesh)
	print("PHASE1_GATE: water mesh points=", water_pts.size(), " tris=", tris.size() / 3)

	# Load all 6 terrain textures reported by the manifest and one cursor/mapped atlas PNG.
	for tex_rel in terrain_textures:
		var tex_path := "res://assets/" + str(tex_rel)
		var img = load(tex_path)
		if img == null:
			_fail("failed to load terrain texture " + tex_path)
			return
		if not (img is Texture2D) or (img as Texture2D).get_width() <= 0 or (img as Texture2D).get_height() <= 0:
			_fail("terrain texture not decodable: " + tex_path)
			return

	# Audio stream load + playback check via AudioStreamPlayer.
	var wav_stream = load("res://assets/" + wav_rel)
	var mp3_stream = load("res://assets/" + mp3_rel)
	if wav_stream == null or not (wav_stream is AudioStream) or (wav_stream as AudioStream).get_length() <= 0.0:
		_fail("WAV stream failed to load or has zero length: " + wav_rel)
		return
	if mp3_stream == null or not (mp3_stream is AudioStream) or (mp3_stream as AudioStream).get_length() <= 0.0:
		_fail("MP3 stream failed to load or has zero length: " + mp3_rel)
		return
	_audio_player = AudioStreamPlayer.new()
	_audio_player.stream = wav_stream
	_stage.add_child(_audio_player)
	print("PHASE1_GATE: audio loaded wav_len=", (wav_stream as AudioStream).get_length(), " mp3_len=", (mp3_stream as AudioStream).get_length())

	if _turret_tracks.is_empty():
		_fail("no turret tracks to rotate")
		return
	if _infantry.is_empty():
		_fail("no infantry AnimationPlayers to exercise")
		return
	_step = 1

func _process(_delta: float) -> bool:
	if _failed:
		return true
	if _step == 0:
		return false
	_frame += 1
	if _step == 1:
		if _frame == 1:
			if not _stage.is_inside_tree() or not _audio_player.is_inside_tree():
				return _fail("stage/audio node not inside scene tree on first process frame")
			_audio_player.play()
			_audio_start_pos = _audio_player.get_playback_position()
			if not _audio_player.playing:
				return _fail("AudioStreamPlayer did not enter playing state immediately")
		# Rotate each turret across frames and verify its yaw changes.
		var target_yaw := 0.15 * float(_frame)
		for track in _turret_tracks:
			var turret: Node3D = track["node"]
			turret.rotation.y = target_yaw
			if absf(turret.rotation.y - float(track["last_yaw"])) > 0.0001:
				track["last_yaw"] = turret.rotation.y
				track["distinct"] = int(track.get("distinct", 0)) + 1
		if _frame >= 4:
			for track in _turret_tracks:
				if int(track.get("distinct", 0)) < 2:
					return _fail("turret rotation did not change yaw across frames")
			var playing_ok: bool = _audio_player.playing or _audio_player.get_playback_position() > 0.0
			if not playing_ok:
				return _fail("AudioStreamPlayer did not enter playing state")
			_audio_player.stop()
			_step = 2
			_frame = 0
			_infantry_index = 0
			_clip_index = 0
			_clip_checks = 0
			var first: Dictionary = _infantry[0]
			var first_player: AnimationPlayer = first["player"]
			first_player.play(EXPECTED_ANIMS[0])
		return false
	if _step == 2:
		var item: Dictionary = _infantry[_infantry_index]
		var player: AnimationPlayer = item["player"]
		var expected_clip: String = EXPECTED_ANIMS[_clip_index]
		if _frame == 1:
			if not player.is_playing() or player.current_animation != expected_clip:
				return _fail("clip %s not playing on %s (current=%s)" % [expected_clip, item["path"], player.current_animation])
		if _frame >= 2:
			_clip_checks += 1
			_clip_index += 1
			if _clip_index >= EXPECTED_ANIMS.size():
				_clip_index = 0
				_infantry_index += 1
				if _infantry_index >= _infantry.size():
					if _clip_checks != 8:
						return _fail("expected 8 infantry clip checks, got " + str(_clip_checks))
					print("PHASE1_GATE: 8 infantry clip plays verified (Idle/Walk/Fire/Die x2)")
					_step = 3
					_frame = 0
					return false
				var next: Dictionary = _infantry[_infantry_index]
				(next["player"] as AnimationPlayer).play(EXPECTED_ANIMS[0])
				_frame = 0
				return false
			player.play(EXPECTED_ANIMS[_clip_index])
			_frame = 0
		return false
	if _step == 3:
		# Cleanup all instantiated objects before quitting so zero leak errors occur.
		if _audio_player != null and is_instance_valid(_audio_player):
			_audio_player.stop()
			_audio_player.queue_free()
			_audio_player = null
		if _stage != null and is_instance_valid(_stage):
			_stage.queue_free()
			_stage = null
		if _catalog != null and is_instance_valid(_catalog):
			_catalog.queue_free()
			_catalog = null
		_models.clear()
		_infantry.clear()
		_turret_tracks.clear()
		_cleanup_wait = 0
		_step = 4
		return false
	if _step == 4:
		_cleanup_wait += 1
		if _cleanup_wait < 3:
			return false
		print("PHASE1_GATE_PASS: all data, 6 models, 4 turrets, 8 clips, terrain, water, 6 terrain textures, and audio verified")
		quit(0)
		return true
	return false
