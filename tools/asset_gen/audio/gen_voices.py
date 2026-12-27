#!/usr/bin/env python3
"""Procedural military-radio voice generator for LiberatedCommander.

Uses espeak-ng for speech synthesis and ffmpeg for tactical radio mastering.
Outputs strictly mono 16-bit signed PCM WAV at 22050 Hz:
  - EVA tactical announcer: <out_dir>/Data/Audio/Speech/English/eva_*.wav (28 clips)
  - Faction unit voices:    <out_dir>/Data/Audio/Sounds/vo_<fac>_<arch>_<act>.wav (45 clips)

100% original lines — zero protected franchise terminology.
"""

from __future__ import annotations

import argparse
import array
import re
import subprocess
import tempfile
import wave
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

SR = 22050

# Forbidden terms check (word-boundary regex to avoid false positives like "area"/"ready").
_FORBIDDEN_RE = re.compile(
    r"\b(?:command\s*&\s*conquer|generals?|zero\s+hour|ea|gla|china|chinese|usa|us\s+army)\b",
    re.IGNORECASE,
)

# ---------------------------------------------------------------------------
# EVA Tactical Announcer (28 lines)
# ---------------------------------------------------------------------------

EVA_PROFILE = {
    "voice": "en-us+f3",
    "pitch": 46,
    "speed": 162,
    "gap": 2,
    "af": (
        "highpass=f=320,lowpass=f=3300,"
        "acompressor=threshold=0.1:ratio=6,"
        "acrusher=bits=12,"
        "aecho=0.8:0.45:16:0.16,"
        "volume=1.35"
    ),
}

EVA_LINES: list[tuple[str, str]] = [
    ("eva_construction_complete", "Construction complete."),
    ("eva_unit_ready", "Unit ready for deployment."),
    ("eva_insufficient_funds", "Insufficient credits."),
    ("eva_low_power", "Warning. Power output critical."),
    ("eva_base_under_attack", "Alert. Command base under attack."),
    ("eva_ally_under_attack", "Alert. Allied forces under attack."),
    ("eva_unit_lost", "Unit destroyed."),
    ("eva_building_lost", "Structure lost."),
    ("eva_upgrade_complete", "Tactical upgrade complete."),
    ("eva_general_promoted", "Commander promoted. New protocols unlocked."),
    ("eva_beacon_detected", "Tactical beacon detected."),
    ("eva_building_stolen", "Warning. Structure captured by hostile forces."),
    ("eva_vehicle_stolen", "Warning. Vehicle commandeered."),
    ("eva_cash_stolen", "Alert. Supply reserves siphoned."),
    ("eva_sabotaged", "Warning. Facility sabotaged."),
    ("eva_sw_own_ready", "Superweapon armed and ready."),
    ("eva_sw_enemy_detected", "Critical alert. Hostile superweapon detected."),
    ("eva_sw_enemy_launched", "Warning. Hostile superweapon launch detected."),
    ("eva_sw_own_launched", "Superweapon launch confirmed."),
    ("eva_sw_ally_launched", "Allied superweapon launch confirmed."),
    ("eva_sw_ally_ready", "Allied superweapon standing by."),
    ("eva_victory", "Mission accomplished. Victory achieved."),
    ("eva_defeat", "Command network lost. Defeat."),
    ("eva_new_objective", "New tactical objective assigned."),
    ("eva_radar_online", "Radar network online."),
    ("eva_radar_offline", "Warning. Radar network offline."),
    ("eva_hero_detected", "Alert. Hostile LiberatedCommander operative detected."),
    ("eva_own_hero_detected", "LiberatedCommander operative deployed."),
]

# ---------------------------------------------------------------------------
# 3 Faction Unit Voice Sets (45 lines: 3 factions x 5 archetypes x 3 actions)
# ---------------------------------------------------------------------------

FACTION_FILTERS: dict[str, str] = {
    "coa": (
        "highpass=f=320,lowpass=f=3300,"
        "acompressor=threshold=0.1:ratio=6,"
        "acrusher=bits=12,volume=1.35"
    ),
    "syn": (
        "highpass=f=280,lowpass=f=3050,"
        "acompressor=threshold=0.09:ratio=7,"
        "acrusher=bits=11,volume=1.40"
    ),
    "ins": (
        "highpass=f=360,lowpass=f=3150,"
        "acompressor=threshold=0.08:ratio=8,"
        "acrusher=bits=10,volume=1.40"
    ),
}

# (voice, pitch, speed, gap)
UNIT_VOICE_PROFILES: dict[tuple[str, str], tuple[str, int, int, int]] = {
    # Coalition: crisp modern tactical
    ("coa", "inf"): ("en-us+m2", 48, 178, 2),
    ("coa", "veh"): ("en-us+iven", 40, 170, 2),
    ("coa", "air"): ("en-gb-x-rp+f2", 52, 182, 2),
    ("coa", "bld"): ("en-us+david", 44, 168, 2),
    ("coa", "hero"): ("en-gb-x-rp+m3", 38, 166, 2),
    # Syndicate: heavy disciplined industrial
    ("syn", "inf"): ("en-gb-x-gbclan+boris", 36, 158, 2),
    ("syn", "veh"): ("en-us+m1", 28, 150, 2),
    ("syn", "air"): ("en-gb+f4", 44, 162, 2),
    ("syn", "bld"): ("en-gb-x-gbclan+edward", 34, 152, 2),
    ("syn", "hero"): ("en-us+adam", 30, 148, 3),
    # Insurgents: gritty scrappy agile
    ("ins", "inf"): ("en-029+m7", 52, 188, 1),
    ("ins", "veh"): ("en-gb-scotland+iven3", 40, 176, 1),
    ("ins", "air"): ("en-029+f5", 56, 192, 1),
    ("ins", "bld"): ("en-gb-scotland+travis", 46, 182, 1),
    ("ins", "hero"): ("en-029+m6", 34, 174, 2),
}

UNIT_LINES: dict[tuple[str, str, str], str] = {
    # Coalition Infantry
    ("coa", "inf", "sel"): "Coalition squad standing by.",
    ("coa", "inf", "mov"): "Advancing to coordinates.",
    ("coa", "inf", "atk"): "Engaging hostile targets!",
    # Coalition Vehicle
    ("coa", "veh", "sel"): "Armor division online, Commander.",
    ("coa", "veh", "mov"): "Rolling out on vector.",
    ("coa", "veh", "atk"): "Main gun locked. Firing!",
    # Coalition Air
    ("coa", "air", "sel"): "LiberatedCommander wing on station.",
    ("coa", "air", "mov"): "Adjusting flight path.",
    ("coa", "air", "atk"): "Payload inbound. Weapons free!",
    # Coalition Builder / Dozer
    ("coa", "bld", "sel"): "Engineering rig ready.",
    ("coa", "bld", "mov"): "Moving to build zone.",
    ("coa", "bld", "atk"): "Clearing the sector.",
    # Coalition Hero
    ("coa", "hero", "sel"): "LiberatedCommander operative ready for orders.",
    ("coa", "hero", "mov"): "On the move, staying dark.",
    ("coa", "hero", "atk"): "Target acquired. Taking the shot.",

    # Syndicate Infantry
    ("syn", "inf", "sel"): "Syndicate troopers awaiting directive.",
    ("syn", "inf", "mov"): "Marching in formation.",
    ("syn", "inf", "atk"): "Suppress all resistance!",
    # Syndicate Vehicle
    ("syn", "veh", "sel"): "Heavy chassis operational.",
    ("syn", "veh", "mov"): "Steel column advancing.",
    ("syn", "veh", "atk"): "Unleashing full ordnance!",
    # Syndicate Air
    ("syn", "air", "sel"): "Interceptor ready for sortie.",
    ("syn", "air", "mov"): "Closing on waypoint.",
    ("syn", "air", "atk"): "Strike confirmed. Open fire!",
    # Syndicate Builder / Dozer
    ("syn", "bld", "sel"): "Foundry crew standing ready.",
    ("syn", "bld", "mov"): "Hauling to site.",
    ("syn", "bld", "atk"): "Demolishing obstruction.",
    # Syndicate Hero
    ("syn", "hero", "sel"): "Syndicate operative online.",
    ("syn", "hero", "mov"): "Proceeding without hesitation.",
    ("syn", "hero", "atk"): "Eliminating priority target!",

    # Insurgents Infantry
    ("ins", "inf", "sel"): "We are ready, Commander!",
    ("ins", "inf", "mov"): "Moving fast, keep low!",
    ("ins", "inf", "atk"): "Hit them with everything!",
    # Insurgents Vehicle
    ("ins", "veh", "sel"): "Engine hot. What is the plan?",
    ("ins", "veh", "mov"): "Flooring it now!",
    ("ins", "veh", "atk"): "Light them up!",
    # Insurgents Air
    ("ins", "air", "sel"): "Eyes on the sky, ready!",
    ("ins", "air", "mov"): "Banking hard to target!",
    ("ins", "air", "atk"): "Rockets away!",
    # Insurgents Builder / Worker
    ("ins", "bld", "sel"): "Tools are packed, what next?",
    ("ins", "bld", "mov"): "On my way there.",
    ("ins", "bld", "atk"): "Clearing the rubble.",
    # Insurgents Hero
    ("ins", "hero", "sel"): "Shadow cell is listening.",
    ("ins", "hero", "mov"): "Slipping past their lines.",
    ("ins", "hero", "atk"): "No escape for them!",
}


def _assert_legal_text(key: str, text: str) -> None:
    m = _FORBIDDEN_RE.search(text)
    if m:
        raise ValueError(f"Forbidden term {m.group(0)!r} found in voice line {key}: {text!r}")


def _normalize_wav_peak(wav_path: Path, target_peak: float = 0.85) -> None:
    with wave.open(str(wav_path), "rb") as wf:
        params = wf.getparams()
        raw = wf.readframes(params.nframes)
    samples = array.array("h")
    samples.frombytes(raw)
    if not samples:
        return
    peak = max(abs(x) for x in samples)
    if peak < 1:
        return
    gain = (target_peak * 32767.0) / peak
    for i, x in enumerate(samples):
        v = int(round(x * gain))
        samples[i] = 32767 if v > 32767 else (-32768 if v < -32768 else v)
    with wave.open(str(wav_path), "wb") as wf:
        wf.setparams(params)
        wf.writeframes(samples.tobytes())


def _synthesize_one(
    key: str,
    text: str,
    voice: str,
    pitch: int,
    speed: int,
    gap: int,
    af: str,
    out_path: Path,
    tmp_dir: Path,
    target_peak: float = 0.85,
) -> dict:
    _assert_legal_text(key, text)
    raw_wav = tmp_dir / f"{key}.raw.wav"
    out_path.parent.mkdir(parents=True, exist_ok=True)

    espeak_cmd = [
        "espeak-ng",
        "-v", voice,
        "-p", str(pitch),
        "-s", str(speed),
        "-g", str(gap),
        "-w", str(raw_wav),
        text,
    ]
    subprocess.run(espeak_cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    ffmpeg_cmd = [
        "ffmpeg",
        "-y",
        "-hide_banner",
        "-loglevel", "error",
        "-i", str(raw_wav),
        "-af", af,
        "-ar", str(SR),
        "-ac", "1",
        "-c:a", "pcm_s16le",
        str(out_path),
    ]
    subprocess.run(ffmpeg_cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _normalize_wav_peak(out_path, target_peak=target_peak)
    raw_wav.unlink(missing_ok=True)
    return {
        "name": key,
        "filename": out_path.name,
        "text": text,
        "size_bytes": out_path.stat().st_size,
    }


def generate_all(out_dir: Path) -> dict:
    """Generate all EVA announcer and faction unit radio voice WAVs."""
    out_root = Path(out_dir)
    eva_dir = out_root / "Data" / "Audio" / "Speech" / "English"
    sounds_dir = out_root / "Data" / "Audio" / "Sounds"
    eva_dir.mkdir(parents=True, exist_ok=True)
    sounds_dir.mkdir(parents=True, exist_ok=True)

    tasks: list[tuple[str, str, str, int, int, int, str, Path, float]] = []
    for key, text in EVA_LINES:
        tasks.append((
            key,
            text,
            EVA_PROFILE["voice"],
            EVA_PROFILE["pitch"],
            EVA_PROFILE["speed"],
            EVA_PROFILE["gap"],
            EVA_PROFILE["af"],
            eva_dir / f"{key}.wav",
            0.85,
        ))
    for (fac, arch, act), text in UNIT_LINES.items():
        key = f"vo_{fac}_{arch}_{act}"
        voice, pitch, speed, gap = UNIT_VOICE_PROFILES[(fac, arch)]
        af = FACTION_FILTERS[fac]
        tasks.append((key, text, voice, pitch, speed, gap, af, sounds_dir / f"{key}.wav", 0.82))

    eva_events: list[dict] = []
    unit_events: list[dict] = []

    with tempfile.TemporaryDirectory(prefix="liberatedcommander_vo_") as td:
        tmp_dir = Path(td)
        with ThreadPoolExecutor(max_workers=6) as pool:
            futs = {}
            for key, text, voice, pitch, speed, gap, af, out_path, target_peak in tasks:
                fut = pool.submit(
                    _synthesize_one, key, text, voice, pitch, speed, gap, af, out_path, tmp_dir, target_peak
                )
                futs[fut] = key
            results: dict[str, dict] = {}
            for fut in as_completed(futs):
                res = fut.result()
                results[res["name"]] = res

    for key, _ in EVA_LINES:
        r = results[key]
        r["relpath"] = f"Data/Audio/Speech/English/{r['filename']}"
        eva_events.append(r)

    for (fac, arch, act) in UNIT_LINES:
        key = f"vo_{fac}_{arch}_{act}"
        r = results[key]
        r["faction"] = fac
        r["archetype"] = arch
        r["action"] = act
        r["relpath"] = f"Data/Audio/Sounds/{r['filename']}"
        unit_events.append(r)

    return {
        "count": len(eva_events) + len(unit_events),
        "sample_rate": SR,
        "channels": 1,
        "sample_width_bits": 16,
        "eva_count": len(eva_events),
        "unit_count": len(unit_events),
        "eva_files": [e["filename"] for e in eva_events],
        "unit_files": [u["filename"] for u in unit_events],
        "eva_events": eva_events,
        "unit_events": unit_events,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate procedural radio voice WAV files.")
    parser.add_argument("--out", required=True, help="Output asset root directory.")
    args = parser.parse_args()
    res = generate_all(Path(args.out))
    print(
        f"Generated {res['count']} voice WAV files "
        f"({res['eva_count']} EVA + {res['unit_count']} unit) into {args.out}"
    )


if __name__ == "__main__":
    main()
