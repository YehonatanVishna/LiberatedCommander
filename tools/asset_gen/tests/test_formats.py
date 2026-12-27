"""Comprehensive round-trip unit tests for tools/asset_gen/formats."""

from __future__ import annotations

import math
import shutil
import struct
import tempfile
import unittest
from pathlib import Path

from tools.asset_gen.formats import (
    ani_writer,
    big_packer,
    csf_writer,
    datachunk,
    map_writer,
    scb_writer,
    tga_writer,
    w3d_writer,
)


def _find_chunk(chunks, chunk_id):
    for cid, is_cont, payload in chunks:
        if cid == chunk_id:
            return is_cont, payload
    raise KeyError(f"Chunk 0x{chunk_id:08X} not found")


class TestW3DWriter(unittest.TestCase):
    def test_static_textured_model_and_v_flip(self) -> None:
        verts = [(0.0, 0.0, 0.0), (2.0, 0.0, 0.0), (0.0, 4.0, 0.0)]
        norms = [(0.0, 0.0, 1.0)] * 3
        tris = [(0, 1, 2)]
        uvs = [(0.0, 0.0), (1.0, 0.25), (0.5, 0.8)]

        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "quad.w3d"
            w3d_writer.write_static_model(
                out,
                "TRI",
                verts,
                norms,
                tris,
                texcoords=uvs,
                texture_name="test.tga",
                shader=w3d_writer.shader_opaque_textured(),
                user_text="clean-room",
            )
            chunks = w3d_writer.parse_w3d_chunks(out.read_bytes())

        self.assertEqual(len(chunks), 1)
        cid, is_cont, subs = chunks[0]
        self.assertEqual(cid, w3d_writer.W3D_CHUNK_MESH)
        self.assertTrue(is_cont)

        _, hdr = _find_chunk(subs, w3d_writer.W3D_CHUNK_MESH_HEADER3)
        self.assertEqual(len(hdr), 116)
        unpacked = struct.unpack("<II16s16sIIIIiIIIIffffffffff", hdr)
        self.assertEqual(unpacked[0], w3d_writer.W3D_MESH_VERSION_4_2)
        self.assertEqual(unpacked[2].rstrip(b"\x00"), b"TRI")
        self.assertEqual(unpacked[4], 1)  # num tris
        self.assertEqual(unpacked[5], 3)  # num verts
        # AABB min/max
        self.assertEqual(unpacked[13:16], (0.0, 0.0, 0.0))
        self.assertEqual(unpacked[16:19], (2.0, 4.0, 0.0))
        # Center (1, 2, 0), radius sqrt(5)
        self.assertAlmostEqual(unpacked[19], 1.0, places=5)
        self.assertAlmostEqual(unpacked[20], 2.0, places=5)
        self.assertAlmostEqual(unpacked[22], math.sqrt(5.0), places=5)

        # Triangle plane normal & dist
        _, tri_bytes = _find_chunk(subs, w3d_writer.W3D_CHUNK_TRIANGLES)
        self.assertEqual(len(tri_bytes), 32)
        i0, i1, i2, _attr, nx, ny, nz, dist = struct.unpack("<IIIIffff", tri_bytes)
        self.assertEqual((i0, i1, i2), (0, 1, 2))
        self.assertAlmostEqual(nz, 1.0, places=5)
        self.assertAlmostEqual(dist, 0.0, places=5)

        # Verify automatic 1.0 - V flip
        _, mpass = _find_chunk(subs, w3d_writer.W3D_CHUNK_MATERIAL_PASS)
        _, tstage = _find_chunk(mpass, w3d_writer.W3D_CHUNK_TEXTURE_STAGE)
        _, uv_bytes = _find_chunk(tstage, w3d_writer.W3D_CHUNK_STAGE_TEXCOORDS)
        u0, v0, u1, v1, u2, v2 = struct.unpack("<6f", uv_bytes)
        self.assertAlmostEqual(v0, 1.0, places=5)
        self.assertAlmostEqual(v1, 0.75, places=5)
        self.assertAlmostEqual(v2, 0.2, places=5)

    def test_hierarchical_skinned_and_shaders(self) -> None:
        self.assertEqual(len(w3d_writer.shader_opaque_textured()), 16)
        self.assertEqual(len(w3d_writer.shader_opaque_untextured()), 16)
        self.assertEqual(len(w3d_writer.shader_alpha_test()), 16)
        self.assertEqual(len(w3d_writer.shader_additive()), 16)

        pivots = [
            w3d_writer.PivotData("RootTransform", w3d_writer.ROOT_PARENT_IDX),
            w3d_writer.PivotData("TURRET", 0, translation=(0.0, 0.0, 1.5), rotation=(0.0, 0.0, 0.0, 1.0)),
        ]
        md = w3d_writer.MeshData(
            mesh_name="HULL",
            vertices=[(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0)],
            normals=[(0.0, 0.0, 1.0)] * 3,
            triangles=[(0, 1, 2)],
            bone_indices=[0, 1, 1],
            shader=w3d_writer.shader_opaque_untextured(),
        )

        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "tank.w3d"
            w3d_writer.write_hierarchical_model(out, "AVTANK", pivots, [(0, md)])
            top = w3d_writer.parse_w3d_chunks(out.read_bytes())

        self.assertEqual([c[0] for c in top], [
            w3d_writer.W3D_CHUNK_HIERARCHY,
            w3d_writer.W3D_CHUNK_MESH,
            w3d_writer.W3D_CHUNK_HLOD,
        ])

        _, htree_subs = _find_chunk(top, w3d_writer.W3D_CHUNK_HIERARCHY)
        _, hhdr = _find_chunk(htree_subs, w3d_writer.W3D_CHUNK_HIERARCHY_HEADER)
        ver, hname, num_piv, *_ = struct.unpack("<I16sIfff", hhdr)
        self.assertEqual(ver, w3d_writer.W3D_HTREE_VERSION_4_1)
        self.assertEqual(hname.rstrip(b"\x00"), b"AVTANK")
        self.assertEqual(num_piv, 2)

        _, mesh_subs = _find_chunk(top, w3d_writer.W3D_CHUNK_MESH)
        _, hdr3 = _find_chunk(mesh_subs, w3d_writer.W3D_CHUNK_MESH_HEADER3)
        attrs = struct.unpack_from("<I", hdr3, 4)[0]
        vchan = struct.unpack_from("<I", hdr3, 68)[0]
        self.assertTrue(attrs & w3d_writer.W3D_MESH_FLAG_GEOMETRY_TYPE_SKIN)
        self.assertTrue(vchan & w3d_writer.W3D_VERTEX_CHANNEL_BONEID)

        _, inf_bytes = _find_chunk(mesh_subs, w3d_writer.W3D_CHUNK_VERTEX_INFLUENCES)
        self.assertEqual(len(inf_bytes), 24)
        self.assertEqual(struct.unpack_from("<H", inf_bytes, 0)[0], 0)
        self.assertEqual(struct.unpack_from("<H", inf_bytes, 8)[0], 1)

        _, hlod_subs = _find_chunk(top, w3d_writer.W3D_CHUNK_HLOD)
        _, lod_arr = _find_chunk(hlod_subs, w3d_writer.W3D_CHUNK_HLOD_LOD_ARRAY)
        _, sub_obj = _find_chunk(lod_arr, w3d_writer.W3D_CHUNK_HLOD_SUB_OBJECT)
        bidx, full_name = struct.unpack("<I32s", sub_obj)
        self.assertEqual(bidx, 0)
        self.assertEqual(full_name.rstrip(b"\x00"), b"AVTANK.HULL")

    def test_animation_roundtrip(self) -> None:
        channels = [
            w3d_writer.AnimChannelData(0, 2, 1, w3d_writer.ANIM_CHANNEL_Z, [0.0, 0.5, 1.0]),
            w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_Q, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.707, 0.707]),
        ]
        bits = [
            w3d_writer.BitChannelData(0, 3, 1, [True, False, True, True], default_val=False),
        ]
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "avtank_idl.w3d"
            w3d_writer.write_animation(out, "IDL", "AVTANK", 4, 30, channels, bits)
            top = w3d_writer.parse_w3d_chunks(out.read_bytes())

        _, anim_subs = _find_chunk(top, w3d_writer.W3D_CHUNK_ANIMATION)
        _, ahdr = _find_chunk(anim_subs, w3d_writer.W3D_CHUNK_ANIMATION_HEADER)
        ver, name, hname, nframes, fps = struct.unpack("<I16s16sII", ahdr)
        self.assertEqual(ver, w3d_writer.W3D_HANIM_VERSION_4_1)
        self.assertEqual(name.rstrip(b"\x00"), b"IDL")
        self.assertEqual(hname.rstrip(b"\x00"), b"AVTANK")
        self.assertEqual((nframes, fps), (4, 30))

        _, bchan = _find_chunk(anim_subs, w3d_writer.W3D_CHUNK_BIT_CHANNEL)
        ff, lf, ctype, piv, defv, mask_byte = struct.unpack("<HHHHBB", bchan)
        self.assertEqual((ff, lf, ctype, piv, defv), (0, 3, w3d_writer.BIT_CHANNEL_VIS, 1, 0))
        self.assertEqual(mask_byte, 0b00001101)  # bits 0, 2, 3 set


class TestTGAWriter(unittest.TestCase):
    @unittest.skipUnless(
        shutil.which("identify") and shutil.which("convert"),
        "ImageMagick (identify/convert) is required for PNG round-trip",
    )
    def test_tga_24_32_zhca_bmp_ico_png_atlas(self) -> None:
        img = tga_writer.ImageRGBA.new(8, 8, (10, 20, 30, 255))
        img.set_pixel(0, 0, (255, 0, 0, 200))
        img.set_pixel(7, 7, (0, 0, 255, 128))

        with tempfile.TemporaryDirectory() as td:
            p32 = Path(td) / "t32.tga"
            p24 = Path(td) / "t24.tga"
            pbmp = Path(td) / "t.bmp"
            pico = Path(td) / "t.ico"
            ppng = Path(td) / "t.png"

            img.save_tga(p32, bits=32, flip_v=True)
            img.save_tga(p24, bits=24, flip_v=True)
            img.save_bmp(pbmp, width=16, height=16)
            img.save_ico(pico, sizes=(16, 32))
            img.save_png(ppng)

            r32 = tga_writer.load_tga(p32)
            self.assertEqual(r32.get_pixel(0, 0), (255, 0, 0, 200))
            self.assertEqual(r32.get_pixel(7, 7), (0, 0, 255, 128))

            r24 = tga_writer.load_tga(p24)
            self.assertEqual(r24.get_pixel(0, 0), (255, 0, 0, 255))
            self.assertEqual(r24.get_pixel(7, 7), (0, 0, 255, 255))

            rpng = tga_writer.load_image(ppng)
            self.assertEqual((rpng.width, rpng.height), (8, 8))
            self.assertEqual(rpng.get_pixel(0, 0), (255, 0, 0, 200))

            bmp_raw = pbmp.read_bytes()
            self.assertEqual(bmp_raw[:2], b"BM")
            bw, bh = struct.unpack_from("<ii", bmp_raw, 18)
            self.assertEqual((bw, bh), (16, 16))

            ico_raw = pico.read_bytes()
            res, itype, count = struct.unpack_from("<HHH", ico_raw, 0)
            self.assertEqual((res, itype, count), (0, 1, 2))

            zhca = tga_writer.encode_zhca(img, lambda x, y, c: x < 4, team_alpha=128)
            self.assertEqual(zhca.get_pixel(1, 1)[3], 128)
            self.assertEqual(zhca.get_pixel(6, 1)[3], 255)

        a = tga_writer.ImageRGBA.new(32, 32, (200, 100, 50, 255))
        b = tga_writer.ImageRGBA.new(16, 24, (50, 200, 100, 255))
        atlas, entries = tga_writer.pack_atlas([("BtnA", a), ("BtnB", b)], size=128, padding=2, texture_name="ui_atlas.tga")
        self.assertEqual((atlas.width, atlas.height), (128, 128))
        self.assertEqual(len(entries), 2)
        ini_text = tga_writer.format_mapped_images_ini(entries)
        self.assertIn("MappedImage BtnA", ini_text)
        self.assertIn("Texture = ui_atlas.tga", ini_text)


class TestANIWriter(unittest.TestCase):
    def test_ani_riff_and_hotspot(self) -> None:
        f0 = tga_writer.ImageRGBA.new(32, 32, (0, 0, 0, 0))
        f0.fill_rect(2, 2, 10, 10, (0, 255, 0, 255))
        f1 = tga_writer.ImageRGBA.new(32, 32, (0, 0, 0, 0))
        f1.fill_rect(4, 4, 12, 12, (255, 255, 0, 255))

        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "select.ani"
            ani_writer.write_ani(out, [f0, f1], hotspot_x=5, hotspot_y=7, jiffies=8, rates=[6, 10], seq=[0, 1, 0])
            info = ani_writer.parse_ani(out)

        anih = info["anih"]
        self.assertEqual(anih["cb_size"], 36)
        self.assertEqual(anih["num_frames"], 2)
        self.assertEqual(anih["num_steps"], 3)
        self.assertEqual((anih["cx"], anih["cy"]), (32, 32))
        self.assertEqual(anih["jif_rate"], 8)
        self.assertEqual(info["rate"], [6, 10])
        self.assertEqual(info["seq"], [0, 1, 0])
        frames = info["frames"]
        self.assertEqual(len(frames), 2)
        self.assertEqual(frames[0]["type"], 2)  # CUR
        self.assertEqual((frames[0]["hotspot_x"], frames[0]["hotspot_y"]), (5, 7))


class TestDataChunk(unittest.TestCase):
    def test_toc_nested_and_dict_roundtrip(self) -> None:
        w = datachunk.DataChunkWriter()
        w.begin_chunk("Outer", 3)
        w.write_int(-42)
        w.write_real(3.25)
        w.write_bool(True)
        w.write_ascii("hello")
        w.write_unicode("Ωmega")
        w.write_name_key("MyKey")
        w.write_dict({
            "flag": True,
            "count": 7,
            "ratio": 0.5,
            "label": "alpha",
            "title": datachunk.UnicodeValue("βeta"),
        })
        w.begin_chunk("Inner", 1)
        w.write_byte(0xAB)
        w.end_chunk()
        w.end_chunk()

        blob = w.to_bytes()
        self.assertTrue(blob.startswith(b"CkMp"))

        r = datachunk.DataChunkReader(blob)
        lbl, ver, _ = r.open_chunk()
        self.assertEqual((lbl, ver), ("Outer", 3))
        self.assertEqual(r.read_int(), -42)
        self.assertAlmostEqual(r.read_real(), 3.25, places=5)
        self.assertTrue(r.read_bool())
        self.assertEqual(r.read_ascii(), "hello")
        self.assertEqual(r.read_unicode(), "Ωmega")
        self.assertEqual(r.read_name_key(), "MyKey")
        d = r.read_dict()
        self.assertEqual(d["flag"], (datachunk.DICT_BOOL, True))
        self.assertEqual(d["count"], (datachunk.DICT_INT, 7))
        self.assertEqual(d["ratio"], (datachunk.DICT_REAL, 0.5))
        self.assertEqual(d["label"], (datachunk.DICT_ASCIISTRING, "alpha"))
        self.assertEqual(d["title"], (datachunk.DICT_UNICODESTRING, "βeta"))
        ilbl, iver, _ = r.open_chunk()
        self.assertEqual((ilbl, iver), ("Inner", 1))
        self.assertEqual(r.read_byte(), 0xAB)
        r.close_chunk()
        r.close_chunk()
        self.assertTrue(r.eof())


class TestMapWriter(unittest.TestCase):
    def test_exact_calc_map_crc(self) -> None:
        sample = b"LiberatedCommander"
        expected = 0
        for b in sample:
            hibit = 1 if (expected & 0x80000000) else 0
            expected = ((expected << 1) + b + hibit) & 0xFFFFFFFF
        self.assertEqual(map_writer.calc_map_crc(sample), expected)

        # Ensure high-bit rotation actually kicks in on longer data
        long_data = bytes(range(256))
        self.assertNotEqual(map_writer.calc_map_crc(long_data), 0)

    def test_map_build_parse_and_cache(self) -> None:
        mb = map_writer.MapBuilder("TestSkirmish", playable_w=20, playable_h=16, border=4)
        self.assertEqual(mb.width, 28)
        self.assertEqual(mb.height, 24)
        self.assertEqual(mb.cliff_byte_width, (28 + 7) // 8)

        mb.flatten_rect(4, 4, 20, 16, 12)
        mb.flatten_circle(14, 12, 3, 28)
        mb.add_terrain_class("Grass", width_tiles=4)
        mb.add_terrain_class("Sand", width_tiles=2)
        slot = mb.add_blend_tile(16, horiz=1, custom_blend_edge_class=-1)
        mb.set_blend_index(8, 8, slot)
        mb.set_cliff(27, 10, True)  # tests byteWidth >= 4 last byte!
        mb.add_standard_skirmish_sides(include_subfactions=True)
        self.assertEqual(len(mb.sides), 14)

        wp1 = mb.add_waypoint("Player_1_Start", 100.0, 100.0, path_label_1="LaneA", bi_directional=True)
        wp2 = mb.add_waypoint("Player_2_Start", 200.0, 200.0)
        mb.add_waypoint_link(wp1, wp2)
        mb.add_object("SupplyDock", 150.0, 150.0, owner="PlyrCivilian/teamPlyrCivilian")
        mb.add_polygon_trigger("River1", [(0, 0, 5), (100, 0, 5), (100, 50, 5)], layer_name="Water", is_water=True, is_river=True, river_start=1)

        with tempfile.TemporaryDirectory() as td:
            map_path, tga_path, raw = mb.save(td)
            self.assertTrue(map_path.exists())
            self.assertTrue(tga_path.exists())
            prev = tga_writer.load_tga(tga_path)
            self.assertEqual((prev.width, prev.height), (128, 128))

            entry = map_writer.format_map_cache_entry("Maps\\TestSkirmish\\TestSkirmish.map", raw, num_players=2)
            cache_path = Path(td) / "MapCache.ini"
            map_writer.write_map_cache_ini(cache_path, [entry])
            cache_txt = cache_path.read_text(encoding="latin-1")
            self.assertIn(f"fileCRC = {map_writer.calc_map_crc(raw)}", cache_txt)

        # Round-trip inspect every top-level chunk
        r = datachunk.DataChunkReader(raw)
        seen = {}
        while not r.eof():
            lbl, ver, _ = r.open_chunk()
            seen[lbl] = ver
            if lbl == "HeightMapData":
                self.assertEqual(r.read_int(), 28)
                self.assertEqual(r.read_int(), 24)
                self.assertEqual(r.read_int(), 4)
                nb = r.read_int()
                self.assertEqual(nb, 1)
                self.assertEqual((r.read_int(), r.read_int()), (20, 16))
                ds = r.read_int()
                self.assertEqual(ds, 28 * 24)
                hbytes = r.read_bytes(ds)
                self.assertEqual(hbytes[12 * 28 + 14], 28)
            elif lbl == "BlendTileData":
                ds = r.read_int()
                r.read_bytes(ds * 2 * 4)  # 4 int16 arrays
                cbits = r.read_bytes(24 * 4)
                self.assertTrue(cbits[10 * 4 + (27 >> 3)] & (1 << (27 & 7)))
                num_bmp = r.read_int()
                num_blend = r.read_int()
                num_cliff = r.read_int()
                num_tcls = r.read_int()
                self.assertEqual((num_bmp, num_blend, num_cliff, num_tcls), (20, 2, 1, 2))
                for _ in range(num_tcls):
                    r.read_int(); r.read_int(); r.read_int(); r.read_int(); r.read_ascii()
                self.assertEqual((r.read_int(), r.read_int()), (0, 0))
                r.read_int()  # blend_ndx
                r.read_bytes(6)
                r.read_int()  # custom edge
                self.assertEqual(r.read_uint(), 0x7ADA0000)
            elif lbl == "PolygonTriggers":
                cnt = r.read_int()
                self.assertEqual(cnt, 1)
                self.assertEqual(r.read_ascii(), "River1")
                self.assertEqual(r.read_ascii(), "Water")
                r.read_int()
                self.assertTrue(r.read_bool())
                self.assertTrue(r.read_bool())
                self.assertEqual(r.read_int(), 1)
                self.assertEqual(r.read_int(), 3)
            r.close_chunk()

        self.assertEqual(seen, {
            "HeightMapData": 4,
            "BlendTileData": 8,
            "WorldInfo": 1,
            "SidesList": 3,
            "ObjectsList": 3,
            "WaypointsList": 1,
            "PolygonTriggers": 4,
            "GlobalLighting": 3,
        })


class TestSCBWriter(unittest.TestCase):
    def test_multiplayer_and_skirmish_scb_roundtrip(self) -> None:
        self.assertEqual(scb_writer.K_SCRIPTS_DATA_VERSION_1, 5)
        with tempfile.TemporaryDirectory() as td:
            mp_path = Path(td) / "MultiplayerScripts.scb"
            scb_writer.write_multiplayer_scripts_scb(mp_path)
            mp = scb_writer.read_scb(mp_path)
            self.assertEqual(len(mp["script_lists"]), 1)
            scripts = mp["script_lists"][0].scripts
            self.assertEqual(
                [s.name for s in scripts],
                ["MultiplayerPlayerDefeat", "MultiplayerVictory", "MultiplayerDefeat"],
            )
            self.assertEqual(scripts[0].conditions[0][0].internal_name, "MULTIPLAYER_PLAYER_DEFEAT")
            self.assertEqual(scripts[0].actions[0].internal_name, "LOCALDEFEAT")
            self.assertEqual(scripts[1].actions[0].action_type, scb_writer.ActionType.VICTORY)
            self.assertEqual(scripts[2].actions[0].action_type, scb_writer.ActionType.DEFEAT)

            sk_path = Path(td) / "SkirmishScripts.scb"
            custom = scb_writer.ScriptList(
                scripts=[
                    scb_writer.Script(
                        name="InitAI",
                        conditions=[[scb_writer.ScriptCondition(scb_writer.CondType.CONDITION_TRUE)]],
                        actions=[scb_writer.ScriptAction(scb_writer.ActionType.NO_OP, params=[
                            scb_writer.ScriptParam(scb_writer.ParamType.COORD3D, coord=(1.0, 2.0, 3.0)),
                        ])],
                        actions_false=[scb_writer.ScriptAction(scb_writer.ActionType.NO_OP)],
                    )
                ],
                groups=[scb_writer.ScriptGroup(name="AttackGroup", scripts=[scb_writer.Script(name="Sub")])],
            )
            scb_writer.write_skirmish_scripts_scb(
                sk_path,
                {"SkirmishAmerica": custom},
                teams=[scb_writer.TeamDict(name="teamSkirmishAmerica", owner="SkirmishAmerica")],
            )
            sk = scb_writer.read_scb(sk_path)
            self.assertEqual(sk["players"], ["SkirmishAmerica"])
            self.assertEqual(sk["teams"][0]["teamName"], "teamSkirmishAmerica")
            loaded = sk["script_lists"][0]
            self.assertEqual(loaded.scripts[0].actions[0].params[0].coord, (1.0, 2.0, 3.0))
            self.assertEqual(len(loaded.scripts[0].actions_false), 1)
            self.assertEqual(loaded.groups[0].name, "AttackGroup")


class TestCSFWriter(unittest.TestCase):
    def test_csf_v3_bitwise_not_and_str(self) -> None:
        entries = [
            ("GUI:Play", "Launch LiberatedCommander"),
            ("VOX:Ready", "Ready for orders!", "v_ready.wav"),
            ("UNI:Greek", "Δelta Test"),
        ]
        with tempfile.TemporaryDirectory() as td:
            csf_path = Path(td) / "Generals.csf"
            str_path = Path(td) / "Generals.str"
            csf_writer.write_csf(csf_path, entries, lang_id=0)
            csf_writer.write_str(str_path, entries)

            raw = csf_path.read_bytes()
            self.assertEqual(raw[:4], b" FSC")
            # Confirm bitwise NOT encoding is present for "Launch"
            needle = bytes(b ^ 0xFF for b in "Launch".encode("utf-16-le"))
            self.assertIn(needle, raw)

            lang_id, decoded = csf_writer.read_csf(csf_path)
            self.assertEqual(lang_id, 0)
            self.assertEqual(decoded[0], ("GUI:Play", "Launch LiberatedCommander", None))
            self.assertEqual(decoded[1], ("VOX:Ready", "Ready for orders!", "v_ready.wav"))
            self.assertEqual(decoded[2], ("UNI:Greek", "Δelta Test", None))

            txt = str_path.read_text(encoding="utf-8")
            self.assertIn('GUI:Play\n"Launch LiberatedCommander"\nEND', txt)


class TestBigPacker(unittest.TestCase):
    def test_bigf_endianness_and_payload_readback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "test.big"
            src_file = Path(td) / "extra.txt"
            src_file.write_bytes(b"FROM_DISK")

            total = big_packer.pack_big(p, [
                ("Data/INI/GameData.ini", b"; game data\n"),
                ("ART\\W3D\\UNIT.W3D", b"\x00\x01\x02\x03"),
                ("Data/Extra.txt", src_file),
            ])
            raw = p.read_bytes()
            self.assertEqual(raw[:4], b"BIGF")
            # archiveFileSize little-endian
            self.assertEqual(struct.unpack_from("<I", raw, 4)[0], total)
            self.assertEqual(len(raw), total)
            # numFiles big-endian
            self.assertEqual(struct.unpack_from(">I", raw, 8)[0], 3)

            idx = big_packer.read_big_index(p)
            names = [e[0] for e in idx["entries"]]
            self.assertEqual(names, [
                "data\\ini\\gamedata.ini",
                "art\\w3d\\unit.w3d",
                "data\\extra.txt",
            ])
            self.assertEqual(big_packer.read_big_entry(p, "data/ini/gamedata.ini"), b"; game data\n")
            self.assertEqual(big_packer.read_big_entry(p, "ART/W3D/UNIT.W3D"), b"\x00\x01\x02\x03")
            self.assertEqual(big_packer.read_big_entry(p, "data\\extra.txt"), b"FROM_DISK")


if __name__ == "__main__":
    unittest.main()
