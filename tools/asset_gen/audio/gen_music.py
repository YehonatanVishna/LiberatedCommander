#!/usr/bin/env python3
"""Pure-Python procedural RTS music sequencer & MP3 encoder for OpenCommand: Vanguard.

Synthesizes 10 original stereo tracks using array('f') wavetable oscillators,
sub-bass, percussion, brass/string pads, arpeggiated motifs, Phrygian oud plucks,
and stereo feedback delay/reverb, then encodes to 128 kbps stereo MP3 via ffmpeg.
"""

from __future__ import annotations

import argparse
import array
import math
import random
import subprocess
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path
from typing import Callable

SR = 22050
OUT_SR = 44100
TWO_PI = 2.0 * math.pi

# Precomputed wavetables for fast pure-Python synthesis
_WT_SIZE = 2048
_WT_MASK = _WT_SIZE - 1
_SIN_WT = array.array("f", [math.sin(TWO_PI * i / _WT_SIZE) for i in range(_WT_SIZE)])
_TRI_WT = array.array("f", [
    (4.0 * (i / _WT_SIZE) - 1.0) if (i / _WT_SIZE) < 0.5 else (3.0 - 4.0 * (i / _WT_SIZE))
    for i in range(_WT_SIZE)
])
# Band-limited-ish warm saw (10 harmonics) to avoid harsh aliasing
_SAW_WT = array.array("f", [
    sum((1.0 / h) * math.sin(TWO_PI * h * i / _WT_SIZE) for h in range(1, 11)) * 0.58
    for i in range(_WT_SIZE)
])
# Hollow brassy wave (emphasizing lower harmonics)
_BRASS_WT = array.array("f", [
    (
        1.00 * math.sin(TWO_PI * i / _WT_SIZE)
        + 0.72 * math.sin(TWO_PI * 2 * i / _WT_SIZE)
        + 0.48 * math.sin(TWO_PI * 3 * i / _WT_SIZE)
        + 0.30 * math.sin(TWO_PI * 4 * i / _WT_SIZE)
        + 0.18 * math.sin(TWO_PI * 5 * i / _WT_SIZE)
        + 0.10 * math.sin(TWO_PI * 6 * i / _WT_SIZE)
    ) * 0.46
    for i in range(_WT_SIZE)
])
# Precomputed noise bank (2 seconds) for super-fast percussion hits
_NOISE_RNG = random.Random(42069)
_NOISE_LEN = SR * 2
_NOISE_BUF = array.array("f", [_NOISE_RNG.uniform(-1.0, 1.0) for _ in range(_NOISE_LEN)])


def _midi_hz(midi: float) -> float:
    return 440.0 * (2.0 ** ((midi - 69.0) / 12.0))


def _new_stereo(dur_s: float) -> tuple[array.array, array.array]:
    n = int(round(dur_s * SR))
    return array.array("f", [0.0]) * n, array.array("f", [0.0]) * n


def _pan_gains(pan: float) -> tuple[float, float]:
    # Constant-power pan (-1..+1)
    p = (max(-1.0, min(1.0, pan)) + 1.0) * 0.5 * (math.pi * 0.5)
    return math.cos(p), math.sin(p)


# ---------------------------------------------------------------------------
# Fast event-based instrument renderers
# ---------------------------------------------------------------------------

def _add_pad_chord(
    left: array.array,
    right: array.array,
    start_s: float,
    dur_s: float,
    midi_notes: list[float] | tuple[float, ...],
    gain: float = 0.22,
    wave: str = "brass",
    attack_s: float = 0.35,
    release_s: float = 0.55,
    detune: float = 0.004,
) -> None:
    wt = _BRASS_WT if wave == "brass" else (_SAW_WT if wave == "saw" else _TRI_WT)
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(dur_s * SR), n_total - s0)
    if n <= 0 or not midi_notes:
        return
    att = max(1, int(attack_s * SR))
    rel = max(1, int(release_s * SR))
    rel_start = max(att, n - rel)
    inv_att = 1.0 / att
    inv_rel = 1.0 / max(1, n - rel_start)
    scale = _WT_SIZE / SR
    norm = gain / max(1, len(midi_notes))
    lp_a = 0.14 if wave == "brass" else 0.10
    lp_b = 1.0 - lp_a
    mask = _WT_MASK

    for idx, note in enumerate(midi_notes):
        hz = _midi_hz(note)
        inc1 = hz * scale
        inc2 = hz * (1.0 + detune) * scale
        inc3 = hz * (1.0 - detune) * scale
        pan = -0.45 + 0.90 * (idx / max(1, len(midi_notes) - 1)) if len(midi_notes) > 1 else 0.0
        gl, gr = _pan_gains(pan)
        gl *= norm
        gr *= norm
        p1 = idx * 317.0
        p2 = idx * 719.0
        p3 = idx * 109.0
        y = 0.0
        for i in range(n):
            if i < att:
                env = i * inv_att
            elif i >= rel_start:
                env = (n - i) * inv_rel
            else:
                env = 1.0
            s = (wt[int(p1) & mask] + wt[int(p2) & mask] * 0.6 + wt[int(p3) & mask] * 0.6) * 0.45
            p1 += inc1
            p2 += inc2
            p3 += inc3
            y = lp_b * y + lp_a * s
            v = y * env
            j = s0 + i
            left[j] += v * gl
            right[j] += v * gr


def _add_bass(
    left: array.array,
    right: array.array,
    start_s: float,
    dur_s: float,
    midi_note: float,
    gain: float = 0.34,
    grit: float = 0.35,
    cutoff: float = 0.18,
) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(dur_s * SR), n_total - s0)
    if n <= 0:
        return
    hz = _midi_hz(midi_note)
    scale = _WT_SIZE / SR
    inc_sub = hz * scale
    inc_saw = hz * 2.0 * scale
    sin_wt = _SIN_WT
    saw_wt = _SAW_WT
    mask = _WT_MASK
    ps = 0.0
    pw = 0.0
    y = 0.0
    a = cutoff
    b = 1.0 - a
    att = max(1, int(0.008 * SR))
    dec_k = 3.2 / max(1, n)
    exp = math.exp
    g = gain * 0.707
    for i in range(n):
        env = (i / att) if i < att else exp(-dec_k * (i - att))
        s = sin_wt[int(ps) & mask] * (1.0 - grit * 0.35) + saw_wt[int(pw) & mask] * grit
        ps += inc_sub
        pw += inc_saw
        y = b * y + a * s
        v = y * env * g
        j = s0 + i
        left[j] += v
        right[j] += v


def _add_pluck(
    left: array.array,
    right: array.array,
    start_s: float,
    dur_s: float,
    midi_note: float,
    gain: float = 0.22,
    pan: float = 0.0,
    bright: float = 0.5,
    wave: str = "saw",
) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(dur_s * SR), n_total - s0)
    if n <= 0:
        return
    wt = _SAW_WT if wave == "saw" else (_BRASS_WT if wave == "brass" else _TRI_WT)
    hz = _midi_hz(midi_note)
    scale = _WT_SIZE / SR
    inc = hz * scale
    inc2 = hz * 1.003 * scale
    p1 = 0.0
    p2 = 250.0
    mask = _WT_MASK
    gl, gr = _pan_gains(pan)
    gl *= gain
    gr *= gain
    att = max(1, int(0.005 * SR))
    dec_k = 5.5 / max(1, n)
    exp = math.exp
    y = 0.0
    a0 = 0.08 + 0.50 * bright
    for i in range(n):
        env = (i / att) if i < att else exp(-dec_k * (i - att))
        s = (wt[int(p1) & mask] + wt[int(p2) & mask] * 0.55) * 0.65
        p1 += inc
        p2 += inc2
        a = a0 * (0.25 + 0.75 * env)
        y += a * (s - y)
        v = y * env
        j = s0 + i
        left[j] += v * gl
        right[j] += v * gr


def _add_oud_pluck(
    left: array.array,
    right: array.array,
    start_s: float,
    dur_s: float,
    midi_note: float,
    gain: float = 0.26,
    pan: float = 0.0,
) -> None:
    """Karplus-Strong plucked string simulating an acoustic desert oud."""
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(dur_s * SR), n_total - s0)
    if n <= 0:
        return
    hz = max(55.0, _midi_hz(midi_note))
    period = max(4, int(round(SR / hz)))
    ring = array.array("f", [0.0]) * period
    seed = int((midi_note * 131 + start_s * 997)) % (_NOISE_LEN - period - 1)
    prev = 0.0
    for k in range(period):
        x = _NOISE_BUF[seed + k]
        prev = 0.65 * prev + 0.35 * x
        ring[k] = prev
    gl, gr = _pan_gains(pan)
    gl *= gain * 1.4
    gr *= gain * 1.4
    idx = 0
    damp = 0.992
    for i in range(n):
        cur = ring[idx]
        nxt = ring[idx + 1] if (idx + 1) < period else ring[0]
        y = 0.5 * (cur + nxt) * damp
        ring[idx] = y
        idx += 1
        if idx >= period:
            idx = 0
        j = s0 + i
        left[j] += cur * gl
        right[j] += cur * gr


def _add_kick(left: array.array, right: array.array, start_s: float, gain: float = 0.52, pitch: float = 115.0) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(0.28 * SR), n_total - s0)
    if n <= 0:
        return
    sin_wt = _SIN_WT
    mask = _WT_MASK
    scale = _WT_SIZE / SR
    phase = 0.0
    exp = math.exp
    inv_sr = 1.0 / SR
    g = gain * 0.707
    for i in range(n):
        t = i * inv_sr
        f = 38.0 + (pitch - 38.0) * exp(-28.0 * t)
        phase += f * scale
        env = exp(-12.5 * t)
        click = _NOISE_BUF[i & 255] * exp(-180.0 * t) * 0.25
        v = (sin_wt[int(phase) & mask] * env + click) * g
        j = s0 + i
        left[j] += v
        right[j] += v


def _add_snare(left: array.array, right: array.array, start_s: float, gain: float = 0.30, metallic: float = 0.0) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(0.22 * SR), n_total - s0)
    if n <= 0:
        return
    exp = math.exp
    inv_sr = 1.0 / SR
    sin_wt = _SIN_WT
    mask = _WT_MASK
    off = (s0 * 7) % (_NOISE_LEN - n - 1)
    y = 0.0
    prev = 0.0
    g = gain * 0.707
    for i in range(n):
        t = i * inv_sr
        w = _NOISE_BUF[off + i]
        # Simple band-limiting
        hp = w - prev
        prev = w
        y += 0.55 * (hp - y)
        body = sin_wt[int(185.0 * t * _WT_SIZE) & mask] * exp(-26.0 * t) * 0.45
        ring = sin_wt[int(712.0 * t * _WT_SIZE) & mask] * exp(-19.0 * t) * metallic
        v = (y * exp(-18.0 * t) * 0.8 + body + ring) * g
        j = s0 + i
        left[j] += v
        right[j] += v


def _add_hat(left: array.array, right: array.array, start_s: float, gain: float = 0.14, open_hat: bool = False, pan: float = 0.18) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    dur = 0.16 if open_hat else 0.055
    n = min(int(dur * SR), n_total - s0)
    if n <= 0:
        return
    gl, gr = _pan_gains(pan)
    gl *= gain
    gr *= gain
    dec = 18.0 if open_hat else 68.0
    inv_sr = 1.0 / SR
    exp = math.exp
    off = (s0 * 13) % (_NOISE_LEN - n - 1)
    prev = 0.0
    for i in range(n):
        w = _NOISE_BUF[off + i]
        hp = w - prev
        prev = w
        v = hp * exp(-dec * i * inv_sr)
        j = s0 + i
        left[j] += v * gl
        right[j] += v * gr


def _add_frame_drum(left: array.array, right: array.array, start_s: float, gain: float = 0.42, is_tek: bool = False, pan: float = 0.0) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    dur = 0.14 if is_tek else 0.34
    n = min(int(dur * SR), n_total - s0)
    if n <= 0:
        return
    gl, gr = _pan_gains(pan)
    gl *= gain
    gr *= gain
    sin_wt = _SIN_WT
    mask = _WT_MASK
    scale = _WT_SIZE / SR
    inv_sr = 1.0 / SR
    exp = math.exp
    phase = 0.0
    if is_tek:
        for i in range(n):
            t = i * inv_sr
            f = 340.0 + 180.0 * exp(-40.0 * t)
            phase += f * scale
            slap = _NOISE_BUF[(i * 3) & 1023] * exp(-55.0 * t) * 0.45
            v = sin_wt[int(phase) & mask] * exp(-28.0 * t) * 0.65 + slap
            j = s0 + i
            left[j] += v * gl
            right[j] += v * gr
    else:
        for i in range(n):
            t = i * inv_sr
            f = 78.0 + 92.0 * exp(-26.0 * t)
            phase += f * scale
            v = sin_wt[int(phase) & mask] * exp(-8.8 * t) + _NOISE_BUF[i & 511] * exp(-95.0 * t) * 0.18
            j = s0 + i
            left[j] += v * gl
            right[j] += v * gr


def _add_anvil(left: array.array, right: array.array, start_s: float, gain: float = 0.18, pan: float = -0.3) -> None:
    n_total = len(left)
    s0 = max(0, int(start_s * SR))
    n = min(int(0.45 * SR), n_total - s0)
    if n <= 0:
        return
    gl, gr = _pan_gains(pan)
    gl *= gain
    gr *= gain
    sin_wt = _SIN_WT
    mask = _WT_MASK
    inv_sr = 1.0 / SR
    exp = math.exp
    s1 = 520.0 * _WT_SIZE * inv_sr
    s2 = 795.0 * _WT_SIZE * inv_sr
    s3 = 1240.0 * _WT_SIZE * inv_sr
    for i in range(n):
        t = i * inv_sr
        env = exp(-9.5 * t)
        v = (
            sin_wt[int(i * s1) & mask] * 0.50
            + sin_wt[int(i * s2) & mask] * 0.32
            + sin_wt[int(i * s3) & mask] * 0.22
        ) * env
        j = s0 + i
        left[j] += v * gl
        right[j] += v * gr


# ---------------------------------------------------------------------------
# Post-FX: stereo cross-delay reverb, fade, soft clip, normalize, MP3 encode
# ---------------------------------------------------------------------------

def _apply_stereo_fx(
    left: array.array,
    right: array.array,
    delay_l_s: float = 0.27,
    delay_r_s: float = 0.39,
    feedback: float = 0.36,
    wet: float = 0.24,
    loop_wrap: bool = False,
) -> None:
    n = len(left)
    dl = max(1, int(delay_l_s * SR))
    dr = max(1, int(delay_r_s * SR))
    bl = array.array("f", [0.0]) * dl
    br = array.array("f", [0.0]) * dr
    il = 0
    ir = 0
    for i in range(n):
        xl = left[i]
        xr = right[i]
        yl = bl[il]
        yr = br[ir]
        # Ping-pong crossfeed with gentle damping
        bl[il] = xl + yr * feedback
        br[ir] = xr + yl * feedback
        left[i] = xl + yl * wet
        right[i] = xr + yr * wet
        il += 1
        if il == dl:
            il = 0
        ir += 1
        if ir == dr:
            ir = 0
    if loop_wrap:
        # Soft cross-wrap a short boundary so looping tracks don't click
        xf = min(n // 16, int(0.08 * SR))
        for i in range(xf):
            a = i / xf
            left[i] = left[i] * a + left[n - xf + i] * (1.0 - a) * 0.25
            right[i] = right[i] * a + right[n - xf + i] * (1.0 - a) * 0.25


def _finalize_stereo(
    left: array.array,
    right: array.array,
    fade_in_s: float = 0.08,
    fade_out_s: float = 0.45,
    drive: float = 1.28,
    peak: float = 0.88,
) -> None:
    n = len(left)
    fi = min(n, int(fade_in_s * SR))
    fo = min(n, int(fade_out_s * SR))
    for i in range(fi):
        g = i / fi
        left[i] *= g
        right[i] *= g
    start = n - fo
    for i in range(fo):
        g = (fo - 1 - i) / max(1, fo)
        left[start + i] *= g
        right[start + i] *= g

    tanh = math.tanh
    norm_d = 1.0 / tanh(drive)
    m = 0.0
    for i in range(n):
        xl = tanh(left[i] * drive) * norm_d
        xr = tanh(right[i] * drive) * norm_d
        left[i] = xl
        right[i] = xr
        al = -xl if xl < 0.0 else xl
        ar = -xr if xr < 0.0 else xr
        if al > m:
            m = al
        if ar > m:
            m = ar
    if m > 1e-6:
        g = peak / m
        for i in range(n):
            left[i] *= g
            right[i] *= g


def _encode_mp3(left: array.array, right: array.array, out_path: Path) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    n = len(left)
    inter = array.array("f", [0.0]) * (n * 2)
    inter[0::2] = left
    inter[1::2] = right
    cmd = [
        "ffmpeg",
        "-y",
        "-hide_banner",
        "-loglevel", "error",
        "-f", "f32le",
        "-ar", str(SR),
        "-ac", "2",
        "-i", "pipe:0",
        "-ar", str(OUT_SR),
        "-c:a", "libmp3lame",
        "-b:a", "128k",
        str(out_path),
    ]
    proc = subprocess.run(cmd, input=inter.tobytes(), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    del proc


# ---------------------------------------------------------------------------
# 10 Original Music Track Compositions
# ---------------------------------------------------------------------------

def track_menu_theme() -> tuple[array.array, array.array]:
    """~45s loopable heroic dark tactical theme (D minor, 110 BPM)."""
    dur = 45.0
    beat = 60.0 / 110.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    chords = [
        (38, [50, 57, 62, 65]),  # Dm
        (34, [46, 53, 58, 62]),  # Bb
        (36, [48, 55, 60, 64]),  # C
        (33, [45, 52, 57, 61]),  # A7-ish heroic tension
    ]
    arp = [62, 65, 69, 74, 72, 69, 65, 69]
    n_bars = int(dur / bar)
    for b in range(n_bars):
        t0 = b * bar
        root, ch = chords[b % len(chords)]
        intensity = 0.55 if b < 4 else (1.0 if b < 16 else 0.72)
        _add_pad_chord(left, right, t0, bar + 0.35, ch, gain=0.22 * intensity, wave="brass", attack_s=0.28, release_s=0.45)
        for q in range(8):
            _add_bass(left, right, t0 + q * (beat * 0.5), beat * 0.48, root, gain=0.28 * intensity, grit=0.42, cutoff=0.20)
        for q in range(4):
            bt = t0 + q * beat
            if q in (0, 2) or (intensity > 0.8 and q == 3):
                _add_kick(left, right, bt, gain=0.44 * intensity, pitch=118.0)
            if q in (1, 3) and b >= 2:
                _add_snare(left, right, bt, gain=0.26 * intensity)
        for e in range(8):
            _add_hat(left, right, t0 + e * (beat * 0.5), gain=0.10 * intensity, open_hat=(e == 7), pan=0.22 if e % 2 else -0.22)
            note = arp[(b * 2 + e) % len(arp)] + (0 if b % 4 < 2 else -2)
            _add_pluck(left, right, t0 + e * (beat * 0.5), beat * 0.42, note, gain=0.16 * intensity, pan=-0.35 + 0.7 * (e % 2), bright=0.65)
        if b >= 4 and b % 2 == 0:
            # Heroic brass call
            _add_pluck(left, right, t0, beat * 1.4, ch[-1] + 12, gain=0.18, pan=0.15, bright=0.45, wave="brass")
            _add_pluck(left, right, t0 + beat * 1.5, beat * 1.2, ch[-2] + 12, gain=0.15, pan=-0.15, bright=0.42, wave="brass")
    _apply_stereo_fx(left, right, 0.27, 0.41, feedback=0.38, wet=0.26, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.12, fade_out_s=0.35, drive=1.25)
    return left, right


def track_coalition_ambient() -> tuple[array.array, array.array]:
    """~30s tense modern synth/strings (A minor, 92 BPM)."""
    dur = 30.0
    beat = 60.0 / 92.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    chords = [
        (33, [57, 60, 64, 67]),  # Am7
        (29, [53, 57, 60, 64]),  # Fmaj7
        (31, [55, 59, 62, 67]),  # G6
        (33, [57, 60, 64, 71]),  # Am9
    ]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        root, ch = chords[b % len(chords)]
        _add_pad_chord(left, right, t0, bar + 0.5, ch, gain=0.20, wave="tri", attack_s=0.65, release_s=0.80, detune=0.005)
        for q in range(4):
            _add_bass(left, right, t0 + q * beat, beat * 0.85, root, gain=0.22, grit=0.18, cutoff=0.12)
        for e in range(8):
            if e % 2 == 0 or (b % 2 == 1 and e == 5):
                _add_pluck(left, right, t0 + e * beat * 0.5, beat * 0.65, ch[e % len(ch)] + 12, gain=0.10, pan=-0.4 + 0.8 * ((e % 3) / 2.0), bright=0.45, wave="tri")
            _add_hat(left, right, t0 + e * beat * 0.5, gain=0.055, pan=0.35 if e % 2 else -0.35)
    _apply_stereo_fx(left, right, 0.33, 0.49, feedback=0.45, wet=0.34, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.20, fade_out_s=0.40, drive=1.18)
    return left, right


def track_coalition_combat() -> tuple[array.array, array.array]:
    """~30s driving tactical percussion + brass (E minor, 132 BPM)."""
    dur = 30.0
    beat = 60.0 / 132.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    chords = [
        (40, [52, 55, 59, 64]),  # Em
        (36, [48, 52, 55, 60]),  # C
        (38, [50, 54, 57, 62]),  # D
        (35, [47, 51, 54, 59]),  # B
    ]
    lead = [64, 67, 71, 74, 71, 67, 66, 64]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        root, ch = chords[b % len(chords)]
        _add_pad_chord(left, right, t0, bar * 0.9, ch, gain=0.20, wave="brass", attack_s=0.14, release_s=0.30)
        for s16 in range(16):
            st = t0 + s16 * (beat * 0.25)
            if s16 % 2 == 0:
                _add_bass(left, right, st, beat * 0.24, root + (12 if s16 in (6, 14) else 0), gain=0.26, grit=0.45, cutoff=0.22)
            _add_hat(left, right, st, gain=0.09 if s16 % 2 == 0 else 0.055, open_hat=(s16 == 14), pan=0.28 if s16 % 2 else -0.28)
        for q in range(4):
            bt = t0 + q * beat
            _add_kick(left, right, bt, gain=0.48, pitch=128.0)
            if q in (1, 3):
                _add_snare(left, right, bt, gain=0.31)
        for e in range(8):
            _add_pluck(left, right, t0 + e * beat * 0.5, beat * 0.36, lead[(e + b) % len(lead)], gain=0.16, pan=-0.3 if e % 2 else 0.3, bright=0.72)
    _apply_stereo_fx(left, right, 0.22, 0.34, feedback=0.32, wet=0.22, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.08, fade_out_s=0.35, drive=1.34)
    return left, right


def track_syndicate_ambient() -> tuple[array.array, array.array]:
    """~30s heavy industrial low brass/pulse (C minor, 84 BPM)."""
    dur = 30.0
    beat = 60.0 / 84.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    chords = [
        (36, [48, 55, 60]),  # C5
        (32, [44, 51, 56]),  # Ab5
        (31, [43, 50, 55]),  # G5
        (30, [42, 49, 54]),  # F#5 ominous
    ]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        root, ch = chords[b % len(chords)]
        _add_pad_chord(left, right, t0, bar + 0.4, ch, gain=0.24, wave="brass", attack_s=0.55, release_s=0.70, detune=0.006)
        _add_bass(left, right, t0, bar * 0.9, root - 12, gain=0.30, grit=0.50, cutoff=0.14)
        _add_anvil(left, right, t0 + beat * 2.0, gain=0.14, pan=-0.35 if b % 2 else 0.35)
        for q in range(4):
            _add_bass(left, right, t0 + q * beat, beat * 0.55, root, gain=0.22, grit=0.45, cutoff=0.16)
    _apply_stereo_fx(left, right, 0.35, 0.52, feedback=0.44, wet=0.32, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.20, fade_out_s=0.45, drive=1.35)
    return left, right


def track_syndicate_combat() -> tuple[array.array, array.array]:
    """~30s marching heavy industrial drums + bass (C minor, 118 BPM)."""
    dur = 30.0
    beat = 60.0 / 118.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    riffs = [36, 36, 39, 36, 43, 41, 39, 35]
    chords = [
        [48, 55, 60],
        [48, 51, 55],
        [44, 51, 56],
        [43, 50, 55],
    ]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        _add_pad_chord(left, right, t0, bar * 0.92, chords[b % len(chords)], gain=0.22, wave="brass", attack_s=0.16, release_s=0.32, detune=0.006)
        for q in range(4):
            bt = t0 + q * beat
            _add_kick(left, right, bt, gain=0.56, pitch=96.0)
            if q in (1, 3):
                _add_snare(left, right, bt, gain=0.34, metallic=0.28)
                _add_anvil(left, right, bt, gain=0.15, pan=0.28 if q == 1 else -0.28)
        for e in range(8):
            note = riffs[(e + b * 2) % len(riffs)]
            _add_bass(left, right, t0 + e * beat * 0.5, beat * 0.44, note, gain=0.32, grit=0.62, cutoff=0.24)
            _add_hat(left, right, t0 + e * beat * 0.5, gain=0.09, pan=0.18 if e % 2 else -0.18)
    _apply_stereo_fx(left, right, 0.25, 0.37, feedback=0.34, wet=0.24, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.08, fade_out_s=0.35, drive=1.42)
    return left, right


def track_insurgents_ambient() -> tuple[array.array, array.array]:
    """~30s Phrygian Dominant desert oud-like pluck + drone (D Phrygian Dom, 88 BPM)."""
    dur = 30.0
    beat = 60.0 / 88.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    # D Phrygian Dominant: D Eb F# G A Bb C
    scale = [62, 63, 66, 67, 69, 70, 72, 74]
    melody = [0, 1, 2, 4, 3, 2, 1, 0, 2, 3, 5, 4, 2, 1, 0, -1]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        _add_pad_chord(left, right, t0, bar + 0.5, [50, 57], gain=0.18, wave="tri", attack_s=0.70, release_s=0.80, detune=0.006)
        _add_bass(left, right, t0, bar * 0.95, 38, gain=0.20, grit=0.15, cutoff=0.10)
        _add_frame_drum(left, right, t0, gain=0.32, is_tek=False)
        _add_frame_drum(left, right, t0 + beat * 2.5, gain=0.22, is_tek=True, pan=0.25)
        for e in range(4):
            idx = melody[(b * 4 + e) % len(melody)]
            if idx >= 0:
                note = scale[idx % len(scale)]
                _add_oud_pluck(left, right, t0 + e * beat + (0.04 if e % 2 else 0.0), beat * 1.4, note, gain=0.24, pan=-0.25 + 0.5 * (e % 2))
    _apply_stereo_fx(left, right, 0.34, 0.51, feedback=0.46, wet=0.36, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.22, fade_out_s=0.45, drive=1.18)
    return left, right


def track_insurgents_combat() -> tuple[array.array, array.array]:
    """~30s fast frame-drum percussion + Phrygian lead (D Phrygian Dom, 138 BPM)."""
    dur = 30.0
    beat = 60.0 / 138.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    scale = [62, 63, 66, 67, 69, 70, 72, 74]
    motif = [0, 2, 1, 2, 4, 3, 2, 1, 0, 1, 2, 3, 5, 4, 2, 0]
    n_bars = int(dur / bar) + 1
    # Classic fast middle-eastern 4/4 doumbek groove over 8 eighth notes
    dum = (0, 3, 6)
    tek = (1, 2, 4, 5, 7)
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        _add_bass(left, right, t0, bar * 0.9, 38 if b % 2 == 0 else 43, gain=0.24, grit=0.32, cutoff=0.18)
        for e in range(8):
            et = t0 + e * (beat * 0.5)
            if e in dum:
                _add_frame_drum(left, right, et, gain=0.46, is_tek=False)
                _add_kick(left, right, et, gain=0.26, pitch=120.0)
            if e in tek:
                _add_frame_drum(left, right, et, gain=0.28, is_tek=True, pan=0.25 if e % 2 else -0.25)
            note = scale[motif[(b * 8 + e) % len(motif)]]
            _add_oud_pluck(left, right, et, beat * 0.55, note, gain=0.26, pan=-0.22 + 0.44 * (e % 2))
            if b >= 2 and e % 2 == 0:
                _add_pluck(left, right, et, beat * 0.48, note + 12, gain=0.10, pan=0.2 if (e // 2) % 2 else -0.2, bright=0.75, wave="saw")
    _apply_stereo_fx(left, right, 0.21, 0.32, feedback=0.34, wet=0.24, loop_wrap=True)
    _finalize_stereo(left, right, fade_in_s=0.08, fade_out_s=0.35, drive=1.28)
    return left, right


def track_score_victory() -> tuple[array.array, array.array]:
    """~12s triumphant chord resolution (D major, 100 BPM)."""
    dur = 12.0
    beat = 60.0 / 100.0
    left, right = _new_stereo(dur)
    _add_pad_chord(left, right, 0.0, 2.4, [55, 59, 62, 67], gain=0.22, wave="brass", attack_s=0.18, release_s=0.4)   # G
    _add_pad_chord(left, right, 2.0, 2.4, [57, 61, 64, 69], gain=0.24, wave="brass", attack_s=0.18, release_s=0.4)   # A
    _add_pad_chord(left, right, 4.0, 7.6, [50, 57, 62, 66, 69, 74], gain=0.30, wave="brass", attack_s=0.22, release_s=2.4)  # D major grand
    _add_bass(left, right, 0.0, 2.2, 43, gain=0.26, grit=0.25)
    _add_bass(left, right, 2.0, 2.2, 45, gain=0.28, grit=0.28)
    _add_bass(left, right, 4.0, 7.0, 38, gain=0.34, grit=0.30)
    for k in range(12):
        _add_snare(left, right, 3.0 + k * 0.08, gain=0.10 + 0.015 * k)
    for t in (0.0, 1.0, 2.0, 3.0, 4.0):
        _add_kick(left, right, t, gain=0.46 if t == 4.0 else 0.34, pitch=110.0)
    for idx, n in enumerate((62, 66, 69, 74, 78, 81)):
        _add_pluck(left, right, 4.0 + idx * (beat * 0.33), 2.5, n, gain=0.16, pan=-0.5 + idx * 0.2, bright=0.7, wave="tri")
    _apply_stereo_fx(left, right, 0.28, 0.42, feedback=0.44, wet=0.32, loop_wrap=False)
    _finalize_stereo(left, right, fade_in_s=0.04, fade_out_s=1.8, drive=1.22)
    return left, right


def track_score_defeat() -> tuple[array.array, array.array]:
    """~12s somber minor chord resolution (D minor, 72 BPM)."""
    dur = 12.0
    left, right = _new_stereo(dur)
    _add_pad_chord(left, right, 0.0, 3.6, [55, 58, 62, 65], gain=0.20, wave="tri", attack_s=0.45, release_s=0.9)    # Gm7
    _add_pad_chord(left, right, 3.0, 3.6, [52, 55, 58, 62], gain=0.20, wave="tri", attack_s=0.45, release_s=0.9)    # Edim
    _add_pad_chord(left, right, 5.6, 6.2, [50, 53, 57, 62], gain=0.24, wave="brass", attack_s=0.40, release_s=2.6)  # Dm somber
    _add_bass(left, right, 0.0, 3.2, 43, gain=0.24, grit=0.16, cutoff=0.11)
    _add_bass(left, right, 3.0, 3.0, 40, gain=0.24, grit=0.16, cutoff=0.10)
    _add_bass(left, right, 5.6, 6.0, 38, gain=0.28, grit=0.18, cutoff=0.10)
    _add_kick(left, right, 0.0, gain=0.32, pitch=84.0)
    _add_kick(left, right, 5.6, gain=0.38, pitch=78.0)
    for idx, n in enumerate((74, 72, 69, 65, 62)):
        _add_pluck(left, right, 0.5 + idx * 1.15, 2.2, n, gain=0.13, pan=-0.35 + idx * 0.17, bright=0.32, wave="tri")
    _apply_stereo_fx(left, right, 0.38, 0.55, feedback=0.48, wet=0.38, loop_wrap=False)
    _finalize_stereo(left, right, fade_in_s=0.10, fade_out_s=2.2, drive=1.15)
    return left, right


def track_credits_theme() -> tuple[array.array, array.array]:
    """~30s atmospheric outro (F major / D minor, 96 BPM)."""
    dur = 30.0
    beat = 60.0 / 96.0
    bar = beat * 4.0
    left, right = _new_stereo(dur)
    chords = [
        (41, [53, 57, 60, 64]),  # Fmaj7
        (36, [48, 52, 55, 60]),  # C
        (38, [50, 53, 57, 60]),  # Dm7
        (34, [46, 50, 53, 57]),  # Bbmaj7
    ]
    n_bars = int(dur / bar) + 1
    for b in range(n_bars):
        t0 = b * bar
        if t0 >= dur:
            break
        fade = max(0.25, 1.0 - max(0.0, (t0 - 20.0) / 10.0))
        root, ch = chords[b % len(chords)]
        _add_pad_chord(left, right, t0, bar + 0.6, ch, gain=0.22 * fade, wave="tri", attack_s=0.55, release_s=0.90, detune=0.005)
        _add_bass(left, right, t0, bar * 0.9, root, gain=0.22 * fade, grit=0.14, cutoff=0.12)
        for q in range(4):
            _add_pluck(left, right, t0 + q * beat, beat * 1.1, ch[q % len(ch)] + 12, gain=0.13 * fade, pan=-0.4 + 0.8 * (q / 3.0), bright=0.45, wave="tri")
        if b < 8:
            _add_kick(left, right, t0, gain=0.26 * fade, pitch=98.0)
            _add_hat(left, right, t0 + beat * 2.0, gain=0.055 * fade, open_hat=True, pan=0.25)
    _apply_stereo_fx(left, right, 0.36, 0.52, feedback=0.46, wet=0.36, loop_wrap=False)
    _finalize_stereo(left, right, fade_in_s=0.35, fade_out_s=3.2, drive=1.16)
    return left, right


TRACKS: list[tuple[str, str, Callable[[], tuple[array.array, array.array]]]] = [
    ("Menu_Theme.mp3", "menu", track_menu_theme),
    ("Coalition_Ambient_01.mp3", "ambient", track_coalition_ambient),
    ("Coalition_Combat_01.mp3", "combat", track_coalition_combat),
    ("Syndicate_Ambient_01.mp3", "ambient", track_syndicate_ambient),
    ("Syndicate_Combat_01.mp3", "combat", track_syndicate_combat),
    ("Insurgents_Ambient_01.mp3", "ambient", track_insurgents_ambient),
    ("Insurgents_Combat_01.mp3", "combat", track_insurgents_combat),
    ("Score_Victory.mp3", "score", track_score_victory),
    ("Score_Defeat.mp3", "score", track_score_defeat),
    ("Credits_Theme.mp3", "credits", track_credits_theme),
]


def _render_and_encode(filename: str, kind: str, fn_name: str, tracks_dir_str: str) -> dict:
    fn = globals()[fn_name]
    left, right = fn()
    out_path = Path(tracks_dir_str) / filename
    _encode_mp3(left, right, out_path)
    return {
        "name": Path(filename).stem,
        "filename": filename,
        "relpath": f"Data/Audio/Tracks/{filename}",
        "kind": kind,
        "duration_s": round(len(left) / SR, 2),
        "size_bytes": out_path.stat().st_size,
    }


def generate_all(out_dir: Path) -> dict:
    """Generate all 10 original stereo 128 kbps MP3 music tracks."""
    tracks_dir = Path(out_dir) / "Data" / "Audio" / "Tracks"
    tracks_dir.mkdir(parents=True, exist_ok=True)
    results_map: dict[str, dict] = {}
    try:
        with ProcessPoolExecutor(max_workers=4) as pool:
            futs = {
                pool.submit(_render_and_encode, fname, kind, fn.__name__, str(tracks_dir)): fname
                for fname, kind, fn in TRACKS
            }
            for fut in as_completed(futs):
                r = fut.result()
                results_map[r["filename"]] = r
    except Exception:
        # Fallback cleanly to sequential synthesis if multiprocessing is unavailable
        for fname, kind, fn in TRACKS:
            if fname not in results_map:
                r = _render_and_encode(fname, kind, fn.__name__, str(tracks_dir))
                results_map[fname] = r

    events = [results_map[fname] for fname, _, _ in TRACKS]
    return {
        "count": len(events),
        "sample_rate": OUT_SR,
        "channels": 2,
        "bitrate_kbps": 128,
        "files": [e["filename"] for e in events],
        "events": events,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate procedural MP3 music tracks.")
    parser.add_argument("--out", required=True, help="Output asset root directory.")
    args = parser.parse_args()
    res = generate_all(Path(args.out))
    print(f"Generated {res['count']} MP3 music tracks into {Path(args.out) / 'Data/Audio/Tracks'}")


if __name__ == "__main__":
    main()
