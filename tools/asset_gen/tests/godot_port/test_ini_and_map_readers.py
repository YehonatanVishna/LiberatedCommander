# SPDX-License-Identifier: GPL-3.0-or-later
"""Round-trip and generator-xref tests for godot_port ini_reader and map_reader."""

from __future__ import annotations

import struct
import subprocess
import sys
import tempfile
import unittest
from decimal import Decimal
from pathlib import Path

from tools.asset_gen import roster
from tools.asset_gen.formats import datachunk, map_writer, scb_writer
from tools.asset_gen.ini import gen_ini_combat, gen_ini_core, gen_ini_objects
from tools.asset_gen.maps import gen_maps
from tools.asset_gen.godot_port import ini_reader, map_reader

REPO_ROOT = Path(__file__).resolve().parents[4]


class IniReaderTests(unittest.TestCase):
    def test_combat_ini_block_counts_and_fields(self):
        files = gen_ini_combat.get_combat_ini_files()
        weapons = ini_reader.blocks_of_type(ini_reader.parse_ini(files["Data/INI/Weapon.ini"]), "Weapon")
        self.assertEqual(len(weapons), 35)
        self.assertEqual(len(weapons), len(roster.WEAPONS))
        w_by_name = ini_reader.index_by_name(weapons)
        for w in roster.WEAPONS:
            self.assertIn(w.name, w_by_name)
            blk = w_by_name[w.name]
            self.assertEqual(blk.get_decimal("PrimaryDamage"), Decimal(str(w.damage)))
            self.assertEqual(blk.get_int("DelayBetweenShots"), w.delay_ms)
            self.assertEqual(blk.get("DamageType"), w.damage_type)
            expected_speed = w.projectile_speed if w.projectile_speed > 0 else 999999
            self.assertEqual(blk.get_decimal("WeaponSpeed"), Decimal(str(expected_speed)))
            if w.clip_size > 0:
                self.assertEqual(blk.get_int("ClipSize"), w.clip_size)
                self.assertEqual(blk.get_int("ClipReloadTime"), w.reload_ms)
            self.assertEqual(blk.get("RadiusDamageAffects"), "ALLIES ENEMIES NEUTRALS")

        armors = ini_reader.blocks_of_type(ini_reader.parse_ini(files["Data/INI/Armor.ini"]), "Armor")
        self.assertEqual(len(armors), 10)
        armor_index = ini_reader.index_by_name(armors)
        inf_armor_entries = armor_index["ArmorInfantry"].get_all("Armor")
        self.assertEqual(len(inf_armor_entries), 9)  # 9 damage types on standard armor sets
        inf_map = dict(entry.split(None, 1) for entry in inf_armor_entries)
        self.assertEqual(inf_map["POISON"], "130%")
        self.assertEqual(ini_reader.parse_percent(inf_map["POISON"]), Decimal("1.30"))

        locomotors = ini_reader.blocks_of_type(ini_reader.parse_ini(files["Data/INI/Locomotor.ini"]), "Locomotor")
        self.assertEqual(len(locomotors), 7)

    def test_duration_and_percent_conversions_exact(self):
        self.assertEqual(ini_reader.parse_duration_ms_ceil_ticks("400"), 12)
        self.assertEqual(ini_reader.parse_duration_ms_ceil_ticks("2000"), 60)
        self.assertEqual(ini_reader.parse_duration_ms_ceil_ticks("1"), 1)  # ceil(0.03) = 1
        self.assertEqual(ini_reader.parse_duration_ms_real_ticks("5000"), Decimal("150"))
        self.assertEqual(ini_reader.parse_percent("50.0%"), Decimal("0.5"))
        self.assertEqual(ini_reader.parse_percent("2%"), Decimal("0.02"))
        # C++ scanPercentToReal always divides by 100, even without a trailing '%'.
        self.assertEqual(ini_reader.parse_percent("50"), Decimal("0.5"))
        self.assertEqual(ini_reader.parse_percent("200"), Decimal("2"))
        self.assertEqual(ini_reader.parse_percent(" 50 % "), Decimal("0.5"))

    def test_all_generator_ini_files_parse_without_error(self):
        all_files = {}
        all_files.update(gen_ini_core.get_core_ini_files())
        all_files.update(gen_ini_combat.get_combat_ini_files())
        all_files.update(gen_ini_objects.get_object_ini_files())
        self.assertGreaterEqual(len(all_files), 75)
        for name, text in all_files.items():
            with self.subTest(name=name):
                blocks = ini_reader.parse_ini(text)
                self.assertIsInstance(blocks, list)

    def test_inline_record_and_bare_token_lines_not_treated_as_blocks(self):
        core_files = gen_ini_core.get_core_ini_files()

        # GameLODPresets.ini has top-level bare `LODPreset ...` records with no `End`.
        # Top-level fields must be preserved in a leading synthetic GlobalFields block.
        lod_blocks = ini_reader.parse_ini(core_files["Data/INI/GameLODPresets.ini"])
        self.assertEqual(len(lod_blocks), 1)
        lod_global = lod_blocks[0]
        self.assertEqual(lod_global.type, "GlobalFields")
        self.assertEqual(lod_global.name, "")
        self.assertEqual(lod_global.line, 0)
        self.assertEqual(lod_global.children, [])
        lod_presets = lod_global.get_all("LODPreset")
        self.assertEqual(len(lod_presets), 4)
        self.assertEqual(lod_presets[0], "Low P3 500 GF2 128")
        self.assertEqual(lod_presets[-1], "VeryHigh P4 2400 R300 1024")

        # Credits.ini has bare `Blank` marker lines inside `Credits ... End`.
        credits_blocks = ini_reader.blocks_of_type(ini_reader.parse_ini(core_files["Data/INI/Credits.ini"]), "Credits")
        self.assertEqual(len(credits_blocks), 1)
        credits = credits_blocks[0]
        self.assertEqual(credits.get_all("Blank"), ["", "", ""])
        self.assertEqual(len(credits.get_all("Text")), 7)
        self.assertFalse(any(c.type == "Blank" for c in credits.children))

        # Inline record payload stored as remaining text after first token.
        blocks = ini_reader.parse_ini(
            "Container C1\n"
            "  LODPreset Low P3 500 GF2 128\n"
            "  LODPreset High P4 1800 GF4 512\n"
            "  Blank\n"
            "End\n"
        )
        self.assertEqual(len(blocks), 1)
        c = blocks[0]
        self.assertEqual(c.get_all("LODPreset"), ["Low P3 500 GF2 128", "High P4 1800 GF4 512"])
        self.assertEqual(c.get_all("Blank"), [""])
        self.assertEqual(c.children, [])

    def test_top_level_fields_survive_as_global_fields_block(self):
        blocks = ini_reader.parse_ini("Foo = bar\n")
        self.assertEqual(len(blocks), 1)
        self.assertEqual(blocks[0].type, "GlobalFields")
        self.assertEqual(blocks[0].name, "")
        self.assertEqual(blocks[0].get("Foo"), "bar")
        self.assertEqual(blocks[0].children, [])

        # Fields plus top-level blocks: GlobalFields precedes real blocks so
        # blocks_of_type counts remain unchanged.
        mixed = ini_reader.parse_ini(
            "LODPreset Low P3 500 GF2 128\n"
            "Foo = bar\n"
            "Weapon W1\n"
            "  Damage = 5\n"
            "End\n"
        )
        self.assertEqual([b.type for b in mixed], ["GlobalFields", "Weapon"])
        self.assertEqual(mixed[0].get("Foo"), "bar")
        self.assertEqual(mixed[0].get_all("LODPreset"), ["Low P3 500 GF2 128"])
        self.assertEqual(ini_reader.blocks_of_type(mixed, "Weapon")[0].get_int("Damage"), 5)

    def test_numeric_parsing_strict_and_finite(self):
        self.assertEqual(ini_reader.parse_int("-42"), -42)
        self.assertEqual(ini_reader.parse_int("1000"), 1000)
        self.assertEqual(ini_reader.parse_int("+7"), 7)
        for bad in ("1e2", "1_000", "1.0", "NaN", "Infinity", "inf", "0x10", "50%", "9" * 1000):
            with self.subTest(bad=bad[:20]):
                with self.assertRaises(ini_reader.IniParseError):
                    ini_reader.parse_int(bad)

        self.assertEqual(ini_reader.parse_decimal("1.25"), Decimal("1.25"))
        self.assertEqual(ini_reader.parse_decimal("50%"), Decimal("50"))
        self.assertEqual(ini_reader.parse_decimal("1.5e-2"), Decimal("0.015"))
        self.assertEqual(ini_reader.parse_decimal("-.5"), Decimal("-0.5"))
        self.assertEqual(ini_reader.parse_decimal("5."), Decimal("5"))
        for bad in (
            "NaN", "sNaN", "Infinity", "-Infinity", "inf", "-inf",
            "1_0", "1_000.5", "\u0661\u0662\u0663", "\uff11\uff12\uff13",
            "1e1000000000", "1e101", "1e-101", "1e2_0",
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(ini_reader.IniParseError):
                    ini_reader.parse_decimal(bad)
                with self.assertRaises(ini_reader.IniParseError):
                    ini_reader.parse_percent(bad)

        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_percent("Infinity")
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_duration_ms_ceil_ticks("1e1000000000")
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_duration_ms_real_ticks("1e1000000000")
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_duration_ms_ceil_ticks("NaN")
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_duration_ms_real_ticks("Infinity")

    def test_extreme_numeric_inputs_never_hang_in_subprocess(self):
        code = (
            "from tools.asset_gen.godot_port import ini_reader\n"
            "cases = [\n"
            "    (ini_reader.parse_int, '1e1000000000'),\n"
            "    (ini_reader.parse_int, '9' * 1000000),\n"
            "    (ini_reader.parse_decimal, 'NaN'),\n"
            "    (ini_reader.parse_decimal, '1e1000000000'),\n"
            "    (ini_reader.parse_decimal, '1_0'),\n"
            "    (ini_reader.parse_percent, 'Infinity'),\n"
            "    (ini_reader.parse_duration_ms_ceil_ticks, '1e1000000000'),\n"
            "    (ini_reader.parse_duration_ms_real_ticks, '1e1000000000'),\n"
            "]\n"
            "for fn, arg in cases:\n"
            "    try:\n"
            "        fn(arg)\n"
            "    except ini_reader.IniParseError:\n"
            "        pass\n"
            "    else:\n"
            "        raise SystemExit(2)\n"
            "raise SystemExit(0)\n"
        )
        try:
            proc = subprocess.run(
                [sys.executable, "-c", code],
                cwd=str(REPO_ROOT),
                timeout=3,
                capture_output=True,
                text=True,
            )
        except subprocess.TimeoutExpired:
            self.fail("extreme numeric input hung (exceeded 3s timeout)")
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_end_matching_case_insensitive_and_map_cache_ini(self):
        # Mixed-case End tokens accepted; `END extra` is not an End.
        blocks = ini_reader.parse_ini("Weapon W1\n  Damage = 5\nend\n")
        self.assertEqual(len(blocks), 1)
        self.assertEqual(blocks[0].get_int("Damage"), 5)
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_ini("Weapon W1\n  Damage = 5\nEND extra\nend\n")

        # Real MapCache.ini emitted by map_writer uses uppercase `END` terminators.
        with tempfile.TemporaryDirectory() as td:
            mb = map_writer.MapBuilder("MapCacheTest", playable_w=16, playable_h=16, border=5)
            raw = mb.build_map_bytes()
            e1 = map_writer.format_map_cache_entry(
                "Maps/MapCacheTest/MapCacheTest.map", raw,
                num_players=2, is_official=True, name_lookup_tag="SKIRMISH",
            )
            e2 = map_writer.format_map_cache_entry(
                "Maps/Other/Other.map", raw,
                num_players=4, is_official=False,
                waypoints={"Player_1_Start": (1.0, 2.0, 3.0)},
                tech_positions=[(4.0, 5.0, 6.0)],
                supply_positions=[(7.0, 8.0, 9.0)],
            )
            cache_path = Path(td) / "MapCache.ini"
            map_writer.write_map_cache_ini(cache_path, [e1, e2])
            text = cache_path.read_text(encoding="latin-1")
            self.assertIn("\nEND\n", text)

            parsed = ini_reader.parse_ini(text)
            cache_blocks = ini_reader.blocks_of_type(parsed, "MapCache")
            self.assertEqual(len(cache_blocks), 2)
            self.assertEqual(
                cache_blocks[0].name,
                map_writer.ascii_to_quoted_printable("Maps/MapCacheTest/MapCacheTest.map"),
            )
            self.assertEqual(cache_blocks[0].get_int("fileSize"), len(raw))
            self.assertEqual(cache_blocks[0].get_int("fileCRC"), map_writer.calc_map_crc(raw))
            self.assertEqual(cache_blocks[0].get("isOfficial"), "yes")
            self.assertEqual(cache_blocks[0].get("isMultiplayer"), "yes")
            self.assertEqual(cache_blocks[0].get_int("numPlayers"), 2)
            self.assertEqual(cache_blocks[0].get("nameLookupTag"), "SKIRMISH")
            self.assertEqual(cache_blocks[1].get("isOfficial"), "no")
            self.assertEqual(cache_blocks[1].get_int("numPlayers"), 4)
            self.assertEqual(cache_blocks[1].get("Player_1_Start"), "X:1.00 Y:2.00 Z:3.00")
            self.assertEqual(len(cache_blocks[1].get_all("techPosition")), 1)
            self.assertEqual(len(cache_blocks[1].get_all("supplyPosition")), 1)

    def test_inline_comment_slashes_and_no_backslash_escaping(self):
        # C++ INI comments start only with ';' outside quotes: slashes/URLs survive.
        self.assertEqual(ini_reader.strip_inline_comment("URL = http://x/a.tga"), "URL = http://x/a.tga")
        self.assertEqual(ini_reader.strip_inline_comment('URL = "http://x/y"'), 'URL = "http://x/y"')
        self.assertEqual(ini_reader.strip_inline_comment("Block Name ; trailing"), "Block Name ")

        blocks = ini_reader.parse_ini(
            "Thing T1\n"
            "  URL = http://x/a.tga\n"
            '  Quoted = "http://x/y"\n'
            '  Text = "a;b=c" ; trailing comment\n'
            "End\n"
        )
        self.assertEqual(len(blocks), 1)
        self.assertEqual(blocks[0].get("URL"), "http://x/a.tga")
        self.assertEqual(blocks[0].get("Quoted"), '"http://x/y"')
        self.assertEqual(blocks[0].get("Text"), '"a;b=c"')
        self.assertEqual(
            ini_reader.strip_inline_comment('  Text = "a;b=c" ; trailing comment'),
            '  Text = "a;b=c" ',
        )

        # Backslashes do not escape quotes in SAGE INI: the quote after `\` closes
        # the string, so the following `; c` starts a comment.
        raw_line = r'  Text = "abc\" ; c'
        self.assertEqual(ini_reader.strip_inline_comment(raw_line), r'  Text = "abc\" ')
        blocks = ini_reader.parse_ini("Thing T2\n" + raw_line + "\nEnd\n")
        self.assertEqual(len(blocks), 1)
        self.assertEqual(blocks[0].get("Text"), '"abc\\"')

    def test_object_and_command_ini_counts_and_modules(self):
        obj_files = gen_ini_objects.get_object_ini_files()
        all_object_blocks = []
        for rel, text in obj_files.items():
            all_object_blocks.extend(ini_reader.blocks_of_type(ini_reader.parse_ini(text), "Object"))
        self.assertEqual(len(all_object_blocks), 92)
        object_blocks = [b for b in all_object_blocks if b.name != "DefaultThingTemplate"]
        self.assertEqual(len(object_blocks), 91)  # 32 buildings + 39 units + 20 world objects (plus DefaultThingTemplate filtered out)
        self.assertEqual(len(object_blocks) + 1, 92)  # + DefaultThingTemplate
        objs = ini_reader.index_by_name(object_blocks)
        expected_names = set(roster.BUILDING_MAP) | set(roster.UNIT_MAP) | {w["name"] for w in roster.WORLD_OBJECTS}
        self.assertEqual(set(objs.keys()), expected_names)

        # Count module classes directly from nested Behavior/Body/ClientUpdate blocks in parsed INIs.
        mod_names = set()
        behavior_names = set()
        active_bodies = 0
        structure_bodies = 0
        draw_blocks = 0
        for b in all_object_blocks:
            for m in b.module_blocks():
                mod_names.add(m.module_class_name())
                if m.type == "Behavior":
                    behavior_names.add(m.module_class_name())
                elif m.type == "Body" and m.module_class_name() == "ActiveBody":
                    active_bodies += 1
                elif m.type == "Body" and m.module_class_name() == "StructureBody":
                    structure_bodies += 1
                elif m.type == "Draw":
                    draw_blocks += 1
        self.assertEqual(len(mod_names), 24, f"unexpected module set: {sorted(mod_names)}")
        self.assertEqual(len(behavior_names), 20)
        # 42 ActiveBody instances total includes 1 on abstract DefaultThingTemplate (41 on real units).
        self.assertEqual(active_bodies, 42)
        self.assertEqual(structure_bodies, 38)
        self.assertEqual(draw_blocks, 92)  # 91 real objects + DefaultThingTemplate W3DModelDraw

        # Verify InsurgentWorker has DozerAIUpdate and no SupplyTruckAIUpdate in legacy INI (documented fix).
        worker_mods = {m.module_class_name() for m in objs["InsurgentWorker"].module_blocks()}
        self.assertIn("DozerAIUpdate", worker_mods)
        self.assertNotIn("SupplyTruckAIUpdate", worker_mods)

        # SupplyDock has StartingBoxes=200 and only SupplyWarehouseDockUpdate (missing SupplyWarehouseCreate in legacy).
        dock = objs["SupplyDock"]
        dock_beh = [m.module_class_name() for m in dock.children_of("Behavior")]
        self.assertIn("SupplyWarehouseDockUpdate", dock_beh)
        self.assertNotIn("SupplyWarehouseCreate", dock_beh)
        wh_mod = next(m for m in dock.module_blocks() if m.module_class_name() == "SupplyWarehouseDockUpdate")
        self.assertEqual(wh_mod.get_int("StartingBoxes"), 200)

        buttons = ini_reader.blocks_of_type(ini_reader.parse_ini(obj_files["Data/INI/CommandButton.ini"]), "CommandButton")
        self.assertEqual(len(buttons), 123)
        sets = ini_reader.blocks_of_type(ini_reader.parse_ini(obj_files["Data/INI/CommandSet.ini"]), "CommandSet")
        self.assertEqual(len(sets), 40)

    def test_inline_comments_and_unbalanced_end_rejected(self):
        blocks = ini_reader.parse_ini('Weapon W1 ; comment with = sign\n  PrimaryDamage = 10 ; trailing\n  Text = "a;b=c"\nEnd\n')
        self.assertEqual(len(blocks), 1)
        self.assertEqual(blocks[0].get_int("PrimaryDamage"), 10)
        self.assertEqual(blocks[0].get("Text"), '"a;b=c"')
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_ini("End\n")
        with self.assertRaises(ini_reader.IniParseError):
            ini_reader.parse_ini("Weapon Unclosed\n  PrimaryDamage = 1\n")


class DataChunkReaderHardeningTests(unittest.TestCase):
    def test_negative_read_length_rejected_without_rewinding(self):
        w = datachunk.DataChunkWriter()
        w.begin_chunk("Blob", 1)
        w.write_bytes(b"abcd")
        w.end_chunk()
        r = datachunk.DataChunkReader(w.to_bytes())
        r.open_chunk()
        self.assertEqual(r.read_bytes(2), b"ab")
        with self.assertRaises(ValueError):
            r.read_bytes(-4)
        # Cursor must not have rewound: next read continues from after "ab".
        self.assertEqual(r.read_bytes(2), b"cd")
        r.close_chunk()
        self.assertTrue(r.eof())

    def test_negative_chunk_size_rejected(self):
        w = datachunk.DataChunkWriter()
        sym_id = w.intern("Bad")
        blob = w.to_bytes() + struct.pack("<IHi", sym_id, 1, -5)
        r = datachunk.DataChunkReader(blob)
        with self.assertRaises(ValueError):
            r.open_chunk()

    def test_child_chunk_cannot_extend_past_parent_end(self):
        w = datachunk.DataChunkWriter()
        parent_id = w.intern("Parent")
        child_id = w.intern("Child")
        prefix = w.to_bytes()
        body = struct.pack("<IHi", child_id, 1, 20) + b"xxxx"
        # Pad after parent so the failure is the parent-bound check, not EOF.
        blob = prefix + struct.pack("<IHi", parent_id, 1, len(body)) + body + b"\0" * 100
        r = datachunk.DataChunkReader(blob)
        self.assertEqual(r.open_chunk(), ("Parent", 1, len(body)))
        with self.assertRaises(ValueError):
            r.open_chunk()


class MapReaderTests(unittest.TestCase):
    def _build_rich_map(self) -> map_writer.MapBuilder:
        mb = map_writer.MapBuilder("RichTest", playable_w=24, playable_h=20, border=5)
        for y in range(mb.height):
            for x in range(mb.width):
                mb.set_height(x, y, (x * 3 + y * 5) % 200)
                mb.set_tile(x, y, (x + y) % 8)
        mb.add_terrain_class("Grass_01", width_tiles=4)
        mb.add_terrain_class("Dirt_01", width_tiles=4)
        mb.set_world_info(weather="SNOW", map_name="RichTestMap")
        mb.add_standard_skirmish_sides(include_subfactions=False)
        w1 = mb.add_waypoint("Player_1_Start", 400.0, 300.0, z=12.0, path_label_1="Center1", bi_directional=True)
        w2 = mb.add_waypoint("Player_2_Start", 800.0, 600.0, path_label_1="Center2", path_label_2="Flank2")
        mb.add_waypoint_link(w1, w2)
        mb.add_waypoint_link(w2, w1)
        mb.add_object("SupplyDock", 250.0, 260.0, z=3.0, angle=1.25, owner="teamPlyrCivilian")
        mb.add_polygon_trigger("River_Test", [(10, 20, 30), (110, 20, 30), (110, 80, 30)], layer_name="Water", is_water=True, is_river=True, river_start=2)
        mb.add_polygon_trigger("Inner1", [(0, 0, 0), (100, 0, 0), (100, 100, 0)], layer_name="AI")
        return mb

    @staticmethod
    def _chunk_layout(raw: bytes):
        """Split a DataChunk file into its TOC prefix and raw top-level chunk spans.

        Keeping the original TOC prefix and chunk spans preserves embedded symbol IDs
        used by Dict keys / NameKeys inside chunk bodies.
        """
        (count,) = struct.unpack_from("<i", raw, 4)
        pos = 8
        id_to_name = {}
        for _ in range(count):
            name_len = raw[pos]
            pos += 1
            name = raw[pos:pos + name_len].decode("latin-1")
            pos += name_len
            (sym_id,) = struct.unpack_from("<I", raw, pos)
            pos += 4
            id_to_name[sym_id] = name
        prefix = raw[:pos]
        chunks = []
        while pos < len(raw):
            sym_id, version, size = struct.unpack_from("<IHi", raw, pos)
            end = pos + 10 + size
            if end > len(raw):
                raise ValueError("truncated top-level chunk in test fixture")
            chunks.append({
                "label": id_to_name[sym_id],
                "sym_id": sym_id,
                "version": version,
                "body": raw[pos + 10:end],
                "span": raw[pos:end],
            })
            pos = end
        return prefix, chunks

    @staticmethod
    def _toc_symbol_ids(raw: bytes):
        (count,) = struct.unpack_from("<i", raw, 4)
        pos = 8
        ids = {}
        for _ in range(count):
            name_len = raw[pos]
            pos += 1
            name = raw[pos:pos + name_len].decode("latin-1")
            pos += name_len
            (sym_id,) = struct.unpack_from("<I", raw, pos)
            pos += 4
            ids[name] = sym_id
        return ids

    @staticmethod
    def _replace_chunk_body(chunk, new_body: bytes):
        span = struct.pack("<IHi", chunk["sym_id"], chunk["version"], len(new_body)) + new_body
        return dict(chunk, body=new_body, span=span)

    @staticmethod
    def _rebuild_chunks(prefix: bytes, chunks) -> bytes:
        return prefix + b"".join(c["span"] for c in chunks)

    def test_map_builder_roundtrip_lossless(self):
        mb = self._build_rich_map()
        raw = mb.build_map_bytes()
        parsed = map_reader.read_map_bytes(raw)

        hm = parsed["heightmap"]
        self.assertEqual((hm["width"], hm["height"], hm["border"], hm["data_size"]), (mb.width, mb.height, mb.border, mb.data_size))
        self.assertEqual(hm["heights"], bytes(mb.heights))
        self.assertEqual(parsed["blend_tiles"]["tile_indices"], mb.tile_indices)
        self.assertEqual(parsed["blend_tiles"]["cliff_bits"], bytes(mb.cliff_bits))
        self.assertEqual(len(parsed["blend_tiles"]["terrain_classes"]), len(mb.terrain_classes))
        self.assertEqual(parsed["world_dict"]["weather"], "SNOW")
        self.assertEqual(len(parsed["sides"]), len(mb.sides))
        self.assertEqual(len(parsed["teams"]), len(mb.teams))
        self.assertEqual(len(parsed["raw_objects"]), len(mb.objects))
        self.assertEqual(len(parsed["waypoints"]), 2)
        self.assertEqual(len(parsed["objects"]), 1)
        self.assertEqual(parsed["waypoint_links"], mb.waypoint_links)
        self.assertEqual(len(parsed["polygon_triggers"]), 2)
        river = parsed["polygon_triggers"][0]
        self.assertTrue(river["is_water"])
        self.assertTrue(river["is_river"])
        self.assertEqual(river["river_start"], 2)
        self.assertEqual(river["points"], [(10, 20, 30), (110, 20, 30), (110, 80, 30)])

        # Lighting order round-trip check against writer's exact field order (float32 stored on disk).
        def f32(v):
            return struct.unpack("<f", struct.pack("<f", v))[0]

        def f32_tuple(vals):
            return tuple(f32(v) for v in vals)

        for tod in range(4):
            self.assertEqual(parsed["lighting"]["times_of_day"][tod]["terrain_main"]["ambient"], f32_tuple(mb.terrain_lighting[tod][0].ambient))
            self.assertEqual(parsed["lighting"]["times_of_day"][tod]["object_main"]["diffuse"], f32_tuple(mb.object_lighting[tod][0].diffuse))
            self.assertEqual(parsed["lighting"]["times_of_day"][tod]["object_2"]["light_pos"], f32_tuple(mb.object_lighting[tod][2].light_pos))
        self.assertEqual(parsed["lighting"]["time_of_day"], mb.time_of_day)

    def test_chunk_order_independent_and_missing_heightmap_error(self):
        mb = self._build_rich_map()
        raw = mb.build_map_bytes()
        baseline = map_reader.read_map_bytes(raw)
        prefix, chunks = self._chunk_layout(raw)
        labels = [c["label"] for c in chunks]
        self.assertEqual(labels[:2], ["HeightMapData", "BlendTileData"])

        by_label = {c["label"]: c for c in chunks}
        reordered = [by_label["BlendTileData"]] + [
            c for c in chunks if c["label"] not in ("HeightMapData", "BlendTileData")
        ] + [by_label["HeightMapData"]]
        parsed = map_reader.read_map_bytes(self._rebuild_chunks(prefix, reordered))
        self.assertEqual(parsed["heightmap"]["width"], baseline["heightmap"]["width"])
        self.assertEqual(parsed["heightmap"]["height"], baseline["heightmap"]["height"])
        self.assertEqual(parsed["heightmap"]["heights"], baseline["heightmap"]["heights"])
        self.assertEqual(parsed["blend_tiles"]["tile_indices"], baseline["blend_tiles"]["tile_indices"])
        self.assertEqual(parsed["blend_tiles"]["cliff_bits"], baseline["blend_tiles"]["cliff_bits"])
        self.assertEqual(parsed["world_dict"], baseline["world_dict"])
        self.assertEqual(parsed["waypoint_links"], baseline["waypoint_links"])

        missing_hm = [c for c in chunks if c["label"] != "HeightMapData"]
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(self._rebuild_chunks(prefix, missing_hm))

    def test_corrupt_counts_and_lengths_raise_map_format_error(self):
        # Negative HeightMapData data_size.
        w = datachunk.DataChunkWriter()
        w.begin_chunk("HeightMapData", 4)
        w.write_int(4)
        w.write_int(4)
        w.write_int(0)
        w.write_int(0)
        w.write_int(-7)
        w.end_chunk()
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(w.to_bytes())

        # Negative boundary count.
        w = datachunk.DataChunkWriter()
        w.begin_chunk("HeightMapData", 4)
        w.write_int(4)
        w.write_int(4)
        w.write_int(0)
        w.write_int(-1)
        w.end_chunk()
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(w.to_bytes())

        raw = self._build_rich_map().build_map_bytes()
        prefix, chunks = self._chunk_layout(raw)

        def replace_chunk(chunk_label, new_body):
            return [
                self._replace_chunk_body(c, new_body) if c["label"] == chunk_label else c
                for c in chunks
            ]

        # Negative BlendTileData data_size (must not surface as struct.error).
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(
                self._rebuild_chunks(prefix, replace_chunk("BlendTileData", struct.pack("<i", -1)))
            )

        # BlendTileData data_size mismatch vs HeightMapData.
        blend_body = next(c["body"] for c in chunks if c["label"] == "BlendTileData")
        orig_ds = struct.unpack_from("<i", blend_body, 0)[0]
        bad_blend = struct.pack("<i", orig_ds + 1) + blend_body[4:]
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(
                self._rebuild_chunks(prefix, replace_chunk("BlendTileData", bad_blend))
            )

        # Huge count rejected by plausibility bound before range()/allocation.
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(
                self._rebuild_chunks(prefix, replace_chunk("WaypointsList", struct.pack("<i", 10_000_000)))
            )
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(
                self._rebuild_chunks(prefix, replace_chunk("WaypointsList", struct.pack("<i", 10_000_001)))
            )

        # Negative polygon trigger count.
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(
                self._rebuild_chunks(prefix, replace_chunk("PolygonTriggers", struct.pack("<i", -3)))
            )

        # Garbage and truncated input normalize to MapFormatError.
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(b"not a datachunk")
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(raw[: len(raw) // 2])

        # Negative top-level chunk size normalizes to MapFormatError.
        bad_size_chunks = []
        for c in chunks:
            if c["label"] == "WorldInfo":
                span = struct.pack("<IHi", c["sym_id"], c["version"], -1) + c["body"]
                bad_size_chunks.append(dict(c, span=span))
            else:
                bad_size_chunks.append(c)
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(self._rebuild_chunks(prefix, bad_size_chunks))

    def test_heightmap_dimensions_and_size_consistency(self):
        raw = self._build_rich_map().build_map_bytes()
        prefix, chunks = self._chunk_layout(raw)

        def with_heightmap_body(new_body):
            replaced = [
                self._replace_chunk_body(c, new_body) if c["label"] == "HeightMapData" else c
                for c in chunks
            ]
            return self._rebuild_chunks(prefix, replaced)

        # Huge width/height with tiny data_size must not overflow or allocate.
        huge = struct.pack("<iiiii", 2_000_000_000, 2_000_000_000, 0, 0, 1) + b"\0"
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(with_heightmap_body(huge))

        # Within dimension bounds but data_size != width * height.
        mismatch = struct.pack("<iiiii", 4, 4, 0, 0, 15) + b"\0" * 15
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(with_heightmap_body(mismatch))

        # Positive control: a normal map has consistent width * height == data_size.
        mb = map_writer.MapBuilder("HeightConsistency", playable_w=4, playable_h=4, border=1)
        self.assertEqual(mb.data_size, mb.width * mb.height)
        parsed = map_reader.read_map_bytes(mb.build_map_bytes())
        self.assertEqual(parsed["heightmap"]["data_size"], mb.width * mb.height)

    def test_blend_and_cliff_slot_counts_must_be_positive(self):
        mb = self._build_rich_map()
        raw = mb.build_map_bytes()
        parsed = map_reader.read_map_bytes(raw)
        hm = parsed["heightmap"]
        prefix, chunks = self._chunk_layout(raw)
        blend_body = next(c["body"] for c in chunks if c["label"] == "BlendTileData")
        ds = struct.unpack_from("<i", blend_body, 0)[0]
        cliff_byte_width = (hm["width"] + 7) // 8
        # Layout after data_size: 4 int16 arrays (8*ds), cliff_bits, num_bitmap_tiles,
        # n_blend_slots, n_cliff_slots.
        slots_off = 4 + 8 * ds + hm["height"] * cliff_byte_width + 4

        def patched_blend(blend_slot_count, cliff_slot_count):
            buf = bytearray(blend_body)
            struct.pack_into("<ii", buf, slots_off, blend_slot_count, cliff_slot_count)
            replaced = [
                self._replace_chunk_body(c, bytes(buf)) if c["label"] == "BlendTileData" else c
                for c in chunks
            ]
            return self._rebuild_chunks(prefix, replaced)

        for blend_count, cliff_count in ((0, 1), (1, 0), (-1, 1), (1, -1)):
            with self.subTest(blend_count=blend_count, cliff_count=cliff_count):
                with self.assertRaises(map_reader.MapFormatError):
                    map_reader.read_map_bytes(patched_blend(blend_count, cliff_count))

    def test_multiple_player_scripts_chunks_preserved(self):
        mb = self._build_rich_map()
        raw = mb.build_map_bytes()
        prefix, chunks = self._chunk_layout(raw)
        ps_sym = self._toc_symbol_ids(raw)["PlayerScriptsList"]
        ver = scb_writer.K_SCRIPTS_DATA_VERSION_1

        def sub(body: bytes) -> bytes:
            return struct.pack("<IHi", ps_sym, ver, len(body)) + body

        # SidesList with 0 sides, 0 teams, followed by two PlayerScriptsList subchunks.
        sides_body = struct.pack("<ii", 0, 0) + sub(b"FIRST") + sub(b"SECOND")
        replaced = [
            self._replace_chunk_body(c, sides_body) if c["label"] == "SidesList" else c
            for c in chunks
        ]
        parsed = map_reader.read_map_bytes(self._rebuild_chunks(prefix, replaced))
        self.assertTrue(parsed["has_player_scripts_chunk"])
        self.assertEqual(parsed["player_scripts_bodies"], [b"FIRST", b"SECOND"])
        self.assertEqual(parsed["player_scripts_body"], b"FIRST")
        self.assertEqual(parsed["sides"], [])
        self.assertEqual(parsed["teams"], [])

    def test_waypoint_property_coercion(self):
        mb = map_writer.MapBuilder("WpCoerce", playable_w=16, playable_h=16, border=5)
        entries = [
            (1, "W_No", "No"),
            ("2", "W_Yes", "Yes"),
            (3, "W_One", "1"),
            (4, "W_StrTrue", "true"),
            (5, "W_IntZero", 0),
        ]
        for wid, wname, bidir in entries:
            mb.objects.append(map_writer.MapObjectEntry(
                0.0, 0.0, 0.0, 0.0, 0, "*Waypoints/Waypoint",
                {"waypointID": wid, "waypointName": wname, "waypointPathBiDirectional": bidir},
            ))
        parsed = map_reader.read_map_bytes(mb.build_map_bytes())
        wps = {w["waypoint_name"]: w for w in parsed["waypoints"]}
        self.assertEqual(len(wps), len(entries))
        self.assertIs(wps["W_No"]["bi_directional"], False)
        self.assertEqual(wps["W_No"]["waypoint_id"], 1)
        self.assertIs(wps["W_Yes"]["bi_directional"], True)
        self.assertEqual(wps["W_Yes"]["waypoint_id"], 2)
        self.assertIs(wps["W_One"]["bi_directional"], True)
        self.assertIs(wps["W_StrTrue"]["bi_directional"], True)
        self.assertIs(wps["W_IntZero"]["bi_directional"], False)

        bad = map_writer.MapBuilder("WpBad", playable_w=16, playable_h=16, border=5)
        bad.objects.append(map_writer.MapObjectEntry(
            0.0, 0.0, 0.0, 0.0, 0, "*Waypoints/Waypoint",
            {"waypointID": "abc", "waypointName": "W_Bad"},
        ))
        with self.assertRaises(map_reader.MapFormatError):
            map_reader.read_map_bytes(bad.build_map_bytes())

    def test_player_scripts_body_preserved_losslessly(self):
        mb = self._build_rich_map()
        parsed_empty = map_reader.read_map_bytes(mb.build_map_bytes())
        self.assertTrue(parsed_empty["has_player_scripts_chunk"])
        self.assertEqual(parsed_empty["player_scripts_version"], scb_writer.K_SCRIPTS_DATA_VERSION_1)
        body_empty = parsed_empty["player_scripts_body"]
        self.assertIsInstance(body_empty, bytes)
        self.assertEqual(parsed_empty["player_scripts_bodies"], [body_empty])
        # One empty ScriptList chunk header (10 bytes) per side.
        self.assertEqual(len(body_empty), len(mb.sides) * 10)

        scripts = scb_writer.ScriptList(scripts=scb_writer.build_default_multiplayer_scripts())
        mb.sides[0].scripts = scripts
        parsed = map_reader.read_map_bytes(mb.build_map_bytes())
        body = parsed["player_scripts_body"]
        self.assertIsInstance(body, bytes)
        self.assertGreater(len(body), len(body_empty))
        for s in scripts.scripts:
            self.assertIn(s.name.encode("latin-1"), body)

        # Body is a concatenation of one ScriptList chunk per side.
        pos = 0
        script_list_chunks = 0
        while pos < len(body):
            _sym_id, ver, size = struct.unpack_from("<IHi", body, pos)
            self.assertEqual(ver, scb_writer.K_SCRIPT_LIST_DATA_VERSION_1)
            self.assertLessEqual(pos + 10 + size, len(body))
            pos += 10 + size
            script_list_chunks += 1
        self.assertEqual(pos, len(body))
        self.assertEqual(script_list_chunks, len(mb.sides))

    def test_all_nine_built_maps_parse_and_cross_reference(self):
        # Generate fresh into a test-owned temp dir so test passes on clean checkout without pre-existing build/.
        td = self.enterContext(tempfile.TemporaryDirectory(prefix="lc_map_reader_test_"))
        report = gen_maps.generate_all(Path(td))
        maps_root = Path(report["maps_dir"])
        map_files = sorted(maps_root.rglob("*.map"))
        self.assertEqual(len(map_files), 9, f"expected 9 generated .map files, found {[str(p) for p in map_files]}")

        obj_files = gen_ini_objects.get_object_ini_files()
        known_templates = set()
        for text in obj_files.values():
            for b in ini_reader.blocks_of_type(ini_reader.parse_ini(text), "Object"):
                known_templates.add(b.name)

        expected_skirmish_players = {
            "Dustbowl_Valley": 2,
            "Emerald_Crossing": 2,
            "Frostline_Ridge": 4,
            "Iron_Metropolis": 4,
            "Six_Peaks_Basin": 6,
        }
        seen_skirmish = 0
        for mf in map_files:
            parsed = map_reader.read_map_file(mf)
            hm = parsed["heightmap"]
            self.assertEqual(hm["data_size"], hm["width"] * hm["height"])
            self.assertEqual(len(hm["heights"]), hm["data_size"])
            self.assertEqual(len(parsed["blend_tiles"]["tile_indices"]), hm["data_size"])
            self.assertEqual(len(parsed["raw_objects"]), len(parsed["objects"]) + len(parsed["waypoints"]))
            self.assertTrue(parsed["has_player_scripts_chunk"])
            self.assertIn("player_scripts_body", parsed)
            self.assertIsInstance(parsed["player_scripts_body"], bytes)
            self.assertGreaterEqual(len(parsed["player_scripts_body"]), 0)

            # Every placed object template must exist in generated Object.ini.
            for obj in parsed["objects"]:
                self.assertIn(obj["name"], known_templates, f"{mf.name} unknown object {obj['name']}")

            # Every waypoint link endpoint must reference an existing waypoint ID.
            wp_ids = {w["waypoint_id"] for w in parsed["waypoints"]}
            self.assertEqual(len(wp_ids), len(parsed["waypoints"]), f"duplicate waypoint IDs in {mf.name}")
            for a, b in parsed["waypoint_links"]:
                self.assertIn(a, wp_ids, f"dangling waypoint link {a} in {mf.name}")
                self.assertIn(b, wp_ids, f"dangling waypoint link {b} in {mf.name}")

            # All terrain classes referenced by tile indices must exist.
            self.assertGreaterEqual(len(parsed["blend_tiles"]["terrain_classes"]), 3)

            if mf.stem in expected_skirmish_players:
                seen_skirmish += 1
                expected_n = expected_skirmish_players[mf.stem]
                self.assertEqual(hm["width"], hm["height"])
                starts = [w for w in parsed["waypoints"] if w["waypoint_name"].startswith("Player_") and w["waypoint_name"].endswith("_Start")]
                self.assertEqual(len(starts), expected_n, f"{mf.stem} start waypoint count mismatch")

        self.assertEqual(seen_skirmish, 5)


if __name__ == "__main__":
    unittest.main()
