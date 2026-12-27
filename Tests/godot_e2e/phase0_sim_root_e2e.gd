# Godot 4 engine E2E test for Phase 0 `SimRoot` GDExtension.
# Run headless via scripts/run_godot_e2e.py (invokes godot --headless --path godot --script <this file>).
extends SceneTree

var _main: Node = null
# Untyped (Variant) so GDExtension method calls use dynamic dispatch and never
# trip GDScript static analyzer "Cannot find member ... in base Node" checks.
var _sim = null
var _label: Label3D = null
var _failed: bool = false
var _frame: int = 0
var _warmup_tick: int = 0
var _paused_tick: int = -1
var _paused_hash: String = ""

func _fail(msg: String) -> bool:
	if not _failed:
		_failed = true
		print("E2E_FAIL: ", msg)
		quit(1)
	return true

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
	_sim = _main.get_node_or_null("SimRoot")
	_label = _main.get_node_or_null("StatusLabel") as Label3D
	if _sim == null:
		_fail("SimRoot node missing from Main scene")
		return
	if _label == null:
		_fail("StatusLabel (Label3D) missing from Main scene")
		return
	for m in ["get_tick", "get_state_hash_hex", "set_paused"]:
		if not _sim.has_method(m):
			_fail("SimRoot missing Rust method " + m)
			return
	print("E2E: scene instantiated, GDExtension methods present")

func _process(_delta: float) -> bool:
	# Godot SceneTree may run _process once after quit(1) in _initialize(); never
	# dereference null _sim/_label or overwrite exit code 1 with normal return.
	if _failed:
		return true
	if _sim == null or _label == null or _main == null:
		return _fail("SimRoot, StatusLabel, or Main became null before frame processing")
	_frame += 1
	# Give real-time spacing so headless engine delta reflects wall time between frames.
	OS.delay_msec(35)

	match _frame:
		1:
			_warmup_tick = int(_sim.get_tick())
			var label_txt: String = _label.text
			if not label_txt.contains("LiberatedCommander sim core ready"):
				return _fail("StatusLabel text not set by Rust ready(): " + label_txt)
			print("E2E: warmup tick=", _warmup_tick, " label='", label_txt, "'")
		14:
			var t_now: int = int(_sim.get_tick())
			if t_now <= _warmup_tick:
				return _fail("Live 30Hz process accumulator did not advance ticks: warmup=%d now=%d" % [_warmup_tick, t_now])
			print("E2E: live process tick advanced ", _warmup_tick, " -> ", t_now)
			_sim.set_paused(true)
			_paused_tick = int(_sim.get_tick())
			_paused_hash = str(_sim.get_state_hash_hex())
			if _paused_hash.length() != 16:
				return _fail("State hash hex string malformed: " + _paused_hash)
		26:
			var tp: int = int(_sim.get_tick())
			var hp: String = str(_sim.get_state_hash_hex())
			if tp != _paused_tick or hp != _paused_hash:
				return _fail("Sim advanced while paused: tick %d->%d hash_same=%s" % [_paused_tick, tp, str(hp == _paused_hash)])
			print("E2E: pause verified frozen at tick=", tp, " hash=", hp)
			_sim.set_paused(false)
		38:
			var tr: int = int(_sim.get_tick())
			if tr <= _paused_tick:
				return _fail("Sim did not resume after set_paused(false): tick still " + str(tr))
			print("E2E: resume verified, tick advanced to ", tr)
			print("E2E_PASS: Godot 4 + Rust GDExtension live scene E2E passed in ", _frame, " frames")
			if is_instance_valid(_main):
				_main.queue_free()
			quit(0)
			return true

	return false
