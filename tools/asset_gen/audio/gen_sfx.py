#!/usr/bin/env python3
"""Procedural mono 22050 Hz 16-bit PCM WAV SFX generator for OpenCommand: Vanguard.

100% original synthesized audio using Python stdlib only.
Outputs strictly mono 16-bit signed PCM WAV at 22050 Hz into <out_dir>/Data/Audio/Sounds/.
"""

from __future__ import annotations

import argparse
import array
import math
import random
import struct
import wave
from pathlib import Path
from typing import Callable

SR = 22050
TWO_PI = 2.0 * math.pi


# ---------------------------------------------------------------------------
# Low-level DSP helpers (array('f') for fast pure-Python synthesis)
# ---------------------------------------------------------------------------

def _zeros(n: int) -> array.array:
    return array.array("f", [0.0]) * max(0, n)


def _sec(t: float) -> int:
    return max(1, int(round(t * SR)))


def _clamp(x: float, lo: float = -1.0, hi: float = 1.0) -> float:
    return lo if x < lo else (hi if x > hi else x)


def _mix_into(dst: array.array, src: array.array, offset: int = 0, gain: float = 1.0) -> None:
    if offset < 0:
        src_start = -offset
        dst_start = 0
    else:
        src_start = 0
        dst_start = offset
    n = min(len(src) - src_start, len(dst) - dst_start)
    if n <= 0:
        return
    for i in range(n):
        dst[dst_start + i] += src[src_start + i] * gain


def _soft_clip(buf: array.array, drive: float = 1.4) -> None:
    tanh = math.tanh
    norm = 1.0 / tanh(drive)
    for i, x in enumerate(buf):
        buf[i] = tanh(x * drive) * norm


def _normalize(buf: array.array, peak: float = 0.90) -> None:
    m = 0.0
    for x in buf:
        ax = -x if x < 0.0 else x
        if ax > m:
            m = ax
    if m < 1e-6:
        return
    g = peak / m
    for i, x in enumerate(buf):
        buf[i] = x * g


def _apply_fade(buf: array.array, fade_in_s: float = 0.002, fade_out_s: float = 0.015) -> None:
    n = len(buf)
    fi = min(n, int(fade_in_s * SR))
    fo = min(n, int(fade_out_s * SR))
    if fi > 1:
        inv = 1.0 / fi
        for i in range(fi):
            buf[i] *= i * inv
    if fo > 1:
        inv = 1.0 / fo
        start = n - fo
        for i in range(fo):
            buf[start + i] *= (fo - 1 - i) * inv


def _add_delay(buf: array.array, delay_s: float, feedback: float = 0.32, mix: float = 0.25) -> None:
    d = max(1, int(delay_s * SR))
    n = len(buf)
    wet = _zeros(n)
    for i in range(n):
        prev = wet[i - d] if i >= d else 0.0
        val = (buf[i - d] if i >= d else 0.0) + prev * feedback
        wet[i] = val
    for i in range(n):
        buf[i] += wet[i] * mix


def _onepole_lp(buf: array.array, cutoff_hz: float) -> array.array:
    rc = 1.0 / (TWO_PI * max(20.0, cutoff_hz))
    dt = 1.0 / SR
    a = dt / (rc + dt)
    out = _zeros(len(buf))
    y = 0.0
    for i, x in enumerate(buf):
        y += a * (x - y)
        out[i] = y
    return out


def _onepole_hp(buf: array.array, cutoff_hz: float) -> array.array:
    rc = 1.0 / (TWO_PI * max(20.0, cutoff_hz))
    dt = 1.0 / SR
    a = rc / (rc + dt)
    out = _zeros(len(buf))
    y = 0.0
    prev_x = 0.0
    for i, x in enumerate(buf):
        y = a * (y + x - prev_x)
        prev_x = x
        out[i] = y
    return out


def _onepole_lp_sweep(buf: array.array, f_start: float, f_end: float) -> array.array:
    n = len(buf)
    out = _zeros(n)
    y = 0.0
    dt = 1.0 / SR
    inv = 1.0 / max(1, n - 1)
    ratio = f_end / max(20.0, f_start)
    for i, x in enumerate(buf):
        t = i * inv
        fc = max(20.0, min(SR * 0.45, f_start * (ratio ** t)))
        a = (TWO_PI * fc * dt) / (1.0 + TWO_PI * fc * dt)
        y += a * (x - y)
        out[i] = y
    return out


def _biquad_bp(buf: array.array, freq_hz: float, q: float = 1.5) -> array.array:
    f0 = max(30.0, min(SR * 0.45, freq_hz))
    w0 = TWO_PI * f0 / SR
    alpha = math.sin(w0) / (2.0 * max(0.2, q))
    b0 = alpha
    b2 = -alpha
    a0 = 1.0 + alpha
    a1 = -2.0 * math.cos(w0)
    a2 = 1.0 - alpha
    ib0 = b0 / a0
    ib2 = b2 / a0
    ia1 = a1 / a0
    ia2 = a2 / a0
    out = _zeros(len(buf))
    x1 = x2 = y1 = y2 = 0.0
    for i, x0 in enumerate(buf):
        y0 = ib0 * x0 + ib2 * x2 - ia1 * y1 - ia2 * y2
        x2 = x1
        x1 = x0
        y2 = y1
        y1 = y0
        out[i] = y0
    return out


def _biquad_bp_sweep(buf: array.array, f_start: float, f_end: float, q: float = 1.8) -> array.array:
    n = len(buf)
    out = _zeros(n)
    x1 = x2 = y1 = y2 = 0.0
    inv = 1.0 / max(1, n - 1)
    ratio = max(20.0, f_end) / max(20.0, f_start)
    ib0 = ib2 = ia1 = ia2 = 0.0
    sin = math.sin
    cos = math.cos
    for i, x0 in enumerate(buf):
        if (i & 31) == 0:
            t = i * inv
            f0 = max(30.0, min(SR * 0.45, f_start * (ratio ** t)))
            w0 = TWO_PI * f0 / SR
            alpha = sin(w0) / (2.0 * max(0.2, q))
            a0 = 1.0 + alpha
            ib0 = alpha / a0
            ib2 = -alpha / a0
            ia1 = (-2.0 * cos(w0)) / a0
            ia2 = (1.0 - alpha) / a0
        y0 = ib0 * x0 + ib2 * x2 - ia1 * y1 - ia2 * y2
        x2 = x1
        x1 = x0
        y2 = y1
        y1 = y0
        out[i] = y0
    return out


def _white_noise(n: int, rng: random.Random) -> array.array:
    out = _zeros(n)
    uni = rng.uniform
    for i in range(n):
        out[i] = uni(-1.0, 1.0)
    return out


def _pink_noise(n: int, rng: random.Random) -> array.array:
    """Paul Kellet approximate pink noise filter."""
    out = _zeros(n)
    b0 = b1 = b2 = b3 = b4 = b5 = b6 = 0.0
    uni = rng.uniform
    for i in range(n):
        w = uni(-1.0, 1.0)
        b0 = 0.99886 * b0 + w * 0.0555179
        b1 = 0.99332 * b1 + w * 0.0750759
        b2 = 0.96900 * b2 + w * 0.1538520
        b3 = 0.86650 * b3 + w * 0.3104856
        b4 = 0.55000 * b4 + w * 0.5329522
        b5 = -0.7616 * b5 - w * 0.0168980
        out[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362) * 0.18
        b6 = w * 0.115926
    return out


def _env_exp(buf: array.array, attack_s: float, decay_rate: float) -> None:
    n = len(buf)
    a = max(1, int(attack_s * SR))
    inv_sr = 1.0 / SR
    exp = math.exp
    for i in range(n):
        if i < a:
            buf[i] *= i / a
        else:
            buf[i] *= exp(-decay_rate * (i - a) * inv_sr)


def _env_ar_power(buf: array.array, attack_s: float, release_pow: float = 2.0) -> None:
    n = len(buf)
    a = max(1, int(attack_s * SR))
    rem = max(1, n - a)
    for i in range(n):
        if i < a:
            buf[i] *= i / a
        else:
            u = 1.0 - (i - a) / rem
            buf[i] *= u ** release_pow


def _sweep_osc(n: int, f_start: float, f_end: float, wave_type: str = "sine", decay: float = 0.0) -> array.array:
    out = _zeros(n)
    phase = 0.0
    inv_sr = 1.0 / SR
    inv_n = 1.0 / max(1, n - 1)
    ratio = max(1.0, f_end) / max(1.0, f_start)
    sin = math.sin
    exp = math.exp
    for i in range(n):
        t = i * inv_n
        freq = f_start * (ratio ** t)
        phase += TWO_PI * freq * inv_sr
        if wave_type == "sine":
            s = sin(phase)
        elif wave_type == "saw":
            p = (phase / TWO_PI) % 1.0
            s = 2.0 * p - 1.0
        elif wave_type == "square":
            s = 1.0 if sin(phase) >= 0.0 else -1.0
        elif wave_type == "tri":
            p = (phase / TWO_PI) % 1.0
            s = 4.0 * p - 1.0 if p < 0.5 else 3.0 - 4.0 * p
        else:
            s = sin(phase)
        if decay > 0.0:
            s *= exp(-decay * i * inv_sr)
        out[i] = s
    return out


def _fm_tone(n: int, carrier: float, mod_freq: float, mod_index: float, decay: float = 0.0,
             carrier_end: float | None = None) -> array.array:
    out = _zeros(n)
    c_phase = 0.0
    m_phase = 0.0
    inv_sr = 1.0 / SR
    inv_n = 1.0 / max(1, n - 1)
    c_end = carrier if carrier_end is None else carrier_end
    ratio = max(1.0, c_end) / max(1.0, carrier)
    sin = math.sin
    exp = math.exp
    for i in range(n):
        ti = i * inv_sr
        fc = carrier * (ratio ** (i * inv_n))
        m_phase += TWO_PI * mod_freq * inv_sr
        idx = mod_index * (exp(-decay * 0.7 * ti) if decay > 0.0 else 1.0)
        c_phase += TWO_PI * fc * inv_sr
        s = sin(c_phase + idx * sin(m_phase))
        if decay > 0.0:
            s *= exp(-decay * ti)
        out[i] = s
    return out


def _ring_mod(buf: array.array, freq_hz: float) -> array.array:
    out = _zeros(len(buf))
    w = TWO_PI * freq_hz / SR
    sin = math.sin
    for i, x in enumerate(buf):
        out[i] = x * sin(w * i)
    return out


def _add_tone(dst: array.array, offset_s: float, dur_s: float, f_start: float, f_end: float | None = None,
              wave_type: str = "sine", gain: float = 0.5, attack_s: float = 0.005, release_pow: float = 2.0) -> None:
    n = _sec(dur_s)
    t = _sweep_osc(n, f_start, f_start if f_end is None else f_end, wave_type=wave_type)
    _env_ar_power(t, attack_s, release_pow)
    _mix_into(dst, t, _sec(offset_s) if offset_s > 0 else 0, gain)


def _write_wav(path: Path, buf: array.array) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    pcm = array.array("h", [0]) * len(buf)
    for i, x in enumerate(buf):
        v = int(round(_clamp(x) * 32767.0))
        if v > 32767:
            v = 32767
        elif v < -32768:
            v = -32768
        pcm[i] = v
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm.tobytes())


# ---------------------------------------------------------------------------
# WEAPONS (15)
# ---------------------------------------------------------------------------

def _single_rifle_shot(rng: random.Random, pitch: float = 1.0) -> array.array:
    n = _sec(0.24)
    buf = _zeros(n)
    # Supersonic crack
    crack = _onepole_hp(_white_noise(n, rng), 1100.0 * pitch)
    _env_exp(crack, 0.001, 42.0)
    _mix_into(buf, crack, 0, 0.95)
    # Muzzle punch
    thump = _sweep_osc(n, 230.0 * pitch, 58.0 * pitch, "sine", decay=28.0)
    _mix_into(buf, thump, 0, 0.72)
    # Bolt snap
    snap = _biquad_bp(_white_noise(_sec(0.06), rng), 2800.0 * pitch, q=3.0)
    _env_exp(snap, 0.001, 70.0)
    _mix_into(buf, snap, _sec(0.018), 0.35)
    # Short air tail
    tail = _biquad_bp(_pink_noise(n, rng), 620.0 * pitch, q=0.9)
    _env_exp(tail, 0.004, 15.0)
    _mix_into(buf, tail, 0, 0.55)
    return buf


def sfx_rifle(rng: random.Random) -> array.array:
    buf = _single_rifle_shot(rng, 1.0)
    _add_delay(buf, 0.055, feedback=0.18, mix=0.16)
    _soft_clip(buf, 2.2)
    _normalize(buf, 0.92)
    return buf


def sfx_mg_burst(rng: random.Random) -> array.array:
    n = _sec(0.46)
    buf = _zeros(n)
    for k in range(4):
        shot = _single_rifle_shot(rng, pitch=0.92 + rng.uniform(-0.06, 0.07))
        _mix_into(buf, shot, _sec(k * 0.068 + rng.uniform(-0.003, 0.003)), 0.92)
    _add_delay(buf, 0.07, feedback=0.15, mix=0.14)
    _soft_clip(buf, 2.1)
    _normalize(buf, 0.92)
    return buf


def sfx_gatling_shot(rng: random.Random) -> array.array:
    n = _sec(0.16)
    buf = _zeros(n)
    crack = _biquad_bp(_white_noise(n, rng), 1900.0, q=1.1)
    _env_exp(crack, 0.001, 56.0)
    _mix_into(buf, crack, 0, 0.95)
    punch = _sweep_osc(n, 310.0, 95.0, "saw", decay=45.0)
    _mix_into(buf, _onepole_lp(punch, 1100.0), 0, 0.55)
    whine = _sweep_osc(n, 1450.0, 1280.0, "sine", decay=22.0)
    _mix_into(buf, whine, 0, 0.16)
    _soft_clip(buf, 2.3)
    _normalize(buf, 0.88)
    return buf


def sfx_sniper(rng: random.Random) -> array.array:
    n = _sec(1.05)
    buf = _zeros(n)
    crack = _onepole_hp(_white_noise(n, rng), 900.0)
    _env_exp(crack, 0.0008, 22.0)
    _mix_into(buf, crack, 0, 1.0)
    boom = _sweep_osc(n, 190.0, 36.0, "sine", decay=9.5)
    _mix_into(buf, boom, 0, 0.95)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 3200.0, 260.0)
    _env_exp(roar, 0.002, 4.8)
    _mix_into(buf, roar, 0, 0.90)
    bolt = _fm_tone(_sec(0.08), 1100.0, 430.0, 3.2, decay=38.0)
    _mix_into(buf, bolt, _sec(0.32), 0.16)
    _add_delay(buf, 0.19, feedback=0.35, mix=0.30)
    _soft_clip(buf, 2.5)
    _normalize(buf, 0.94)
    return buf


def sfx_cannon_light(rng: random.Random) -> array.array:
    n = _sec(0.55)
    buf = _zeros(n)
    sub = _sweep_osc(n, 165.0, 42.0, "sine", decay=11.0)
    _mix_into(buf, sub, 0, 0.95)
    blast = _onepole_lp_sweep(_white_noise(n, rng), 4200.0, 340.0)
    _env_exp(blast, 0.002, 10.5)
    _mix_into(buf, blast, 0, 0.85)
    clank = _fm_tone(_sec(0.11), 640.0, 290.0, 2.8, decay=32.0)
    _mix_into(buf, clank, _sec(0.015), 0.24)
    _add_delay(buf, 0.11, feedback=0.22, mix=0.18)
    _soft_clip(buf, 2.4)
    _normalize(buf, 0.93)
    return buf


def sfx_cannon_heavy(rng: random.Random) -> array.array:
    n = _sec(1.15)
    buf = _zeros(n)
    sub = _sweep_osc(n, 125.0, 28.0, "sine", decay=5.8)
    _mix_into(buf, sub, 0, 1.0)
    sub2 = _sweep_osc(n, 72.0, 24.0, "tri", decay=4.2)
    _mix_into(buf, sub2, 0, 0.65)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 3600.0, 180.0)
    _env_exp(roar, 0.003, 4.1)
    _mix_into(buf, roar, 0, 1.05)
    crack = _onepole_hp(_white_noise(_sec(0.12), rng), 750.0)
    _env_exp(crack, 0.001, 30.0)
    _mix_into(buf, crack, 0, 0.72)
    breech = _fm_tone(_sec(0.15), 420.0, 195.0, 4.0, decay=24.0)
    _mix_into(buf, breech, _sec(0.08), 0.16)
    _add_delay(buf, 0.18, feedback=0.30, mix=0.25)
    _soft_clip(buf, 2.7)
    _normalize(buf, 0.95)
    return buf


def sfx_cannon_dual(rng: random.Random) -> array.array:
    n = _sec(1.22)
    buf = _zeros(n)
    c1 = sfx_cannon_heavy(rng)
    c2 = sfx_cannon_heavy(rng)
    _mix_into(buf, c1, 0, 0.85)
    _mix_into(buf, c2, _sec(0.055), 0.85)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.95)
    return buf


def sfx_artillery(rng: random.Random) -> array.array:
    n = _sec(1.75)
    buf = _zeros(n)
    thump = _sweep_osc(n, 98.0, 22.0, "sine", decay=3.6)
    _mix_into(buf, thump, 0, 1.0)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 2400.0, 110.0)
    _env_exp(roar, 0.006, 2.5)
    _mix_into(buf, roar, 0, 1.2)
    whoosh = _biquad_bp_sweep(_white_noise(_sec(0.8), rng), 420.0, 1800.0, q=2.6)
    _env_ar_power(whoosh, 0.08, 1.8)
    _mix_into(buf, whoosh, _sec(0.05), 0.25)
    _add_delay(buf, 0.26, feedback=0.38, mix=0.32)
    _soft_clip(buf, 2.5)
    _normalize(buf, 0.94)
    return buf


def sfx_rocket_launch(rng: random.Random) -> array.array:
    n = _sec(0.95)
    buf = _zeros(n)
    pop = _sweep_osc(_sec(0.18), 210.0, 52.0, "sine", decay=20.0)
    _mix_into(buf, pop, 0, 0.65)
    hiss = _biquad_bp_sweep(_white_noise(n, rng), 650.0, 2400.0, q=0.9)
    _env_ar_power(hiss, 0.025, 1.9)
    _mix_into(buf, hiss, 0, 0.95)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 1800.0, 420.0)
    _env_ar_power(roar, 0.02, 1.7)
    _mix_into(buf, roar, 0, 0.72)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.91)
    return buf


def sfx_missile_launch(rng: random.Random) -> array.array:
    n = _sec(1.15)
    buf = _zeros(n)
    eject = _sweep_osc(_sec(0.14), 160.0, 48.0, "tri", decay=22.0)
    _mix_into(buf, eject, 0, 0.75)
    whistle = _biquad_bp_sweep(_white_noise(n, rng), 900.0, 3400.0, q=1.8)
    _env_ar_power(whistle, 0.04, 1.6)
    _mix_into(buf, whistle, _sec(0.03), 0.75)
    motor = _onepole_lp_sweep(_white_noise(n, rng), 3200.0, 620.0)
    _env_ar_power(motor, 0.03, 1.5)
    _mix_into(buf, motor, _sec(0.03), 0.85)
    scream = _sweep_osc(n, 720.0, 1480.0, "saw", decay=2.8)
    _env_ar_power(scream, 0.05, 1.8)
    _mix_into(buf, _onepole_lp(scream, 2000.0), _sec(0.04), 0.14)
    _soft_clip(buf, 2.0)
    _normalize(buf, 0.91)
    return buf


def sfx_flame_burst(rng: random.Random) -> array.array:
    n = _sec(1.05)
    buf = _zeros(n)
    noise = _pink_noise(n, rng)
    roar = _biquad_bp_sweep(noise, 320.0, 1100.0, q=0.7)
    _env_ar_power(roar, 0.06, 1.45)
    _mix_into(buf, roar, 0, 1.2)
    flare = _biquad_bp(_white_noise(n, rng), 1800.0, q=1.1)
    for i in range(n):
        flare[i] *= 0.65 + 0.35 * math.sin(TWO_PI * 19.0 * i / SR + math.sin(i * 0.013) * 2.0)
    _env_ar_power(flare, 0.05, 1.8)
    _mix_into(buf, flare, 0, 0.50)
    low = _onepole_lp(_white_noise(n, rng), 240.0)
    _env_ar_power(low, 0.04, 1.5)
    _mix_into(buf, low, 0, 0.90)
    _soft_clip(buf, 1.8)
    _normalize(buf, 0.90)
    return buf


def sfx_laser_zap(rng: random.Random) -> array.array:
    n = _sec(0.42)
    buf = _zeros(n)
    zap1 = _sweep_osc(n, 2900.0, 210.0, "saw", decay=9.5)
    zap2 = _fm_tone(n, 1650.0, 420.0, 3.8, decay=10.5, carrier_end=150.0)
    _mix_into(buf, _onepole_lp(zap1, 4800.0), 0, 0.55)
    _mix_into(buf, zap2, 0, 0.65)
    snap = _onepole_hp(_white_noise(_sec(0.05), rng), 2400.0)
    _env_exp(snap, 0.001, 60.0)
    _mix_into(buf, snap, 0, 0.45)
    _add_delay(buf, 0.06, feedback=0.28, mix=0.20)
    _soft_clip(buf, 2.1)
    _normalize(buf, 0.89)
    return buf


def sfx_beam_hum(rng: random.Random) -> array.array:
    n = _sec(1.50)
    buf = _zeros(n)
    inv_sr = 1.0 / SR
    sin = math.sin
    for i in range(n):
        t = i * inv_sr
        lfo = 1.0 + 0.025 * sin(TWO_PI * 7.5 * t)
        am = 0.78 + 0.22 * sin(TWO_PI * 16.0 * t)
        s = (
            0.42 * sin(TWO_PI * 110.0 * lfo * t)
            + 0.30 * sin(TWO_PI * 220.4 * lfo * t)
            + 0.18 * sin(TWO_PI * 331.0 * t)
            + 0.14 * sin(TWO_PI * 660.0 * lfo * t + 1.2 * sin(TWO_PI * 55.0 * t))
        ) * am
        buf[i] = s
    sizzle = _biquad_bp(_white_noise(n, rng), 2600.0, q=2.0)
    _mix_into(buf, sizzle, 0, 0.16)
    _apply_fade(buf, 0.03, 0.06)
    _soft_clip(buf, 1.8)
    _normalize(buf, 0.84)
    return buf


def sfx_emp_pulse(rng: random.Random) -> array.array:
    n = _sec(1.35)
    buf = _zeros(n)
    charge = _sweep_osc(_sec(0.18), 320.0, 2600.0, "sine")
    _env_ar_power(charge, 0.04, 0.6)
    _mix_into(buf, charge, 0, 0.42)
    drop = _sweep_osc(_sec(1.15), 220.0, 24.0, "sine", decay=3.2)
    _mix_into(buf, drop, _sec(0.15), 0.95)
    shimmer = _ring_mod(_sweep_osc(_sec(1.0), 1900.0, 140.0, "saw", decay=3.8), 72.0)
    _mix_into(buf, _onepole_lp(shimmer, 3600.0), _sec(0.15), 0.55)
    crackle = _onepole_hp(_white_noise(_sec(0.95), rng), 1800.0)
    _env_exp(crackle, 0.002, 4.5)
    _mix_into(buf, crackle, _sec(0.15), 0.35)
    _add_delay(buf, 0.14, feedback=0.35, mix=0.25)
    _soft_clip(buf, 2.2)
    _normalize(buf, 0.92)
    return buf


def sfx_scud_launch(rng: random.Random) -> array.array:
    n = _sec(1.85)
    buf = _zeros(n)
    clunk = _fm_tone(_sec(0.16), 190.0, 88.0, 3.5, decay=24.0)
    _mix_into(buf, clunk, 0, 0.72)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 320.0, 2400.0)
    _env_ar_power(roar, 0.25, 1.35)
    _mix_into(buf, roar, _sec(0.10), 1.05)
    sub = _sweep_osc(n, 58.0, 118.0, "saw", decay=1.4)
    _env_ar_power(sub, 0.20, 1.5)
    _mix_into(buf, _onepole_lp(sub, 220.0), _sec(0.10), 0.70)
    hiss = _biquad_bp_sweep(_white_noise(n, rng), 500.0, 2800.0, q=1.0)
    _env_ar_power(hiss, 0.22, 1.6)
    _mix_into(buf, hiss, _sec(0.12), 0.55)
    _soft_clip(buf, 2.3)
    _normalize(buf, 0.94)
    return buf


# ---------------------------------------------------------------------------
# IMPACTS / EXPLOSIONS (8)
# ---------------------------------------------------------------------------

def sfx_hit_bullet(rng: random.Random) -> array.array:
    n = _sec(0.18)
    buf = _zeros(n)
    thwack = _sweep_osc(n, 420.0, 110.0, "sine", decay=36.0)
    _mix_into(buf, thwack, 0, 0.65)
    zip_n = _biquad_bp_sweep(_white_noise(n, rng), 3200.0, 1200.0, q=2.5)
    _env_exp(zip_n, 0.001, 44.0)
    _mix_into(buf, zip_n, 0, 0.65)
    ping = _sweep_osc(_sec(0.12), 3400.0, 1900.0, "sine", decay=28.0)
    _mix_into(buf, ping, _sec(0.01), 0.22)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.86)
    return buf


def sfx_hit_armor(rng: random.Random) -> array.array:
    n = _sec(0.36)
    buf = _zeros(n)
    clang = _fm_tone(n, 820.0, 1245.0, 4.5, decay=14.0, carrier_end=640.0)
    _mix_into(buf, clang, 0, 0.68)
    clang2 = _fm_tone(n, 1590.0, 512.0, 2.8, decay=18.0)
    _mix_into(buf, clang2, 0, 0.42)
    thud = _sweep_osc(_sec(0.16), 240.0, 55.0, "sine", decay=24.0)
    _mix_into(buf, thud, 0, 0.72)
    scrape = _onepole_hp(_white_noise(_sec(0.09), rng), 1900.0)
    _env_exp(scrape, 0.001, 40.0)
    _mix_into(buf, scrape, 0, 0.45)
    _soft_clip(buf, 2.1)
    _normalize(buf, 0.90)
    return buf


def _make_explosion(rng: random.Random, dur_s: float, sub_start: float, sub_end: float,
                    roar_decay: float, lp_start: float, lp_end: float, debris: int,
                    delay_s: float, drive: float) -> array.array:
    n = _sec(dur_s)
    buf = _zeros(n)
    sub = _sweep_osc(n, sub_start, sub_end, "sine", decay=roar_decay * 1.1)
    _mix_into(buf, sub, 0, 1.0)
    roar = _onepole_lp_sweep(_pink_noise(n, rng), lp_start, lp_end)
    _env_exp(roar, 0.003, roar_decay)
    _mix_into(buf, roar, 0, 1.35)
    crack = _onepole_hp(_white_noise(_sec(min(0.18, dur_s * 0.3)), rng), 900.0)
    _env_exp(crack, 0.001, 22.0)
    _mix_into(buf, crack, 0, 0.65)
    for _ in range(debris):
        off = _sec(rng.uniform(0.04, dur_s * 0.6))
        dn = _sec(rng.uniform(0.03, 0.11))
        pop = _biquad_bp(_white_noise(dn, rng), rng.uniform(700.0, 2900.0), q=2.2)
        _env_exp(pop, 0.001, rng.uniform(28.0, 55.0))
        _mix_into(buf, pop, off, rng.uniform(0.16, 0.35))
    if delay_s > 0.0:
        _add_delay(buf, delay_s, feedback=0.30, mix=0.26)
    _soft_clip(buf, drive)
    _normalize(buf, 0.95)
    return buf


def sfx_expl_small(rng: random.Random) -> array.array:
    return _make_explosion(rng, 0.62, 160.0, 38.0, 6.2, 3400.0, 220.0, 4, 0.08, 2.2)


def sfx_expl_med(rng: random.Random) -> array.array:
    return _make_explosion(rng, 1.15, 130.0, 28.0, 3.6, 3000.0, 150.0, 8, 0.15, 2.5)


def sfx_expl_large(rng: random.Random) -> array.array:
    return _make_explosion(rng, 1.95, 105.0, 22.0, 2.2, 2600.0, 95.0, 14, 0.24, 2.8)


def sfx_expl_nuke(rng: random.Random) -> array.array:
    n = _sec(3.40)
    buf = _zeros(n)
    # Blinding initial flash crack
    flash = _onepole_hp(_white_noise(_sec(0.28), rng), 600.0)
    _env_exp(flash, 0.001, 14.0)
    _mix_into(buf, flash, 0, 1.0)
    # Colossal shockwave sub
    sub = _sweep_osc(n, 110.0, 18.0, "sine", decay=1.25)
    _mix_into(buf, sub, 0, 1.15)
    sub2 = _sweep_osc(n, 62.0, 16.0, "tri", decay=0.95)
    _mix_into(buf, sub2, _sec(0.18), 0.75)
    # Rolling mushroom thunder
    roar = _onepole_lp_sweep(_pink_noise(n, rng), 2800.0, 75.0)
    _env_exp(roar, 0.015, 0.95)
    _mix_into(buf, roar, 0, 1.55)
    # Secondary pressure wave
    wave2 = _onepole_lp_sweep(_pink_noise(_sec(2.4), rng), 1100.0, 65.0)
    _env_ar_power(wave2, 0.22, 1.6)
    _mix_into(buf, wave2, _sec(0.45), 0.85)
    # Eerie metallic ring tail
    ring = _fm_tone(_sec(2.0), 420.0, 211.0, 1.5, decay=1.8, carrier_end=260.0)
    _mix_into(buf, ring, _sec(0.05), 0.09)
    _add_delay(buf, 0.36, feedback=0.42, mix=0.30)
    _soft_clip(buf, 3.0)
    _normalize(buf, 0.96)
    return buf


def sfx_expl_beam(rng: random.Random) -> array.array:
    n = _sec(1.25)
    buf = _zeros(n)
    snap = _sweep_osc(n, 2400.0, 95.0, "saw", decay=5.5)
    _mix_into(buf, _onepole_lp(snap, 4200.0), 0, 0.65)
    ion = _ring_mod(_pink_noise(n, rng), 320.0)
    _env_exp(ion, 0.002, 4.2)
    _mix_into(buf, ion, 0, 0.95)
    sub = _sweep_osc(n, 160.0, 26.0, "sine", decay=3.8)
    _mix_into(buf, sub, 0, 0.85)
    sizzle = _onepole_hp(_white_noise(n, rng), 2100.0)
    _env_exp(sizzle, 0.002, 5.2)
    _mix_into(buf, sizzle, 0, 0.45)
    _add_delay(buf, 0.14, feedback=0.32, mix=0.25)
    _soft_clip(buf, 2.3)
    _normalize(buf, 0.93)
    return buf


def sfx_expl_chem(rng: random.Random) -> array.array:
    n = _sec(1.25)
    buf = _zeros(n)
    thump = _sweep_osc(_sec(0.45), 115.0, 32.0, "sine", decay=6.8)
    _mix_into(buf, thump, 0, 0.72)
    hiss = _biquad_bp_sweep(_white_noise(n, rng), 2800.0, 950.0, q=1.0)
    _env_exp(hiss, 0.005, 2.7)
    _mix_into(buf, hiss, 0, 0.95)
    # Bubbling acidic modulation
    for k in range(12):
        off = _sec(rng.uniform(0.05, 0.95))
        bn = _sec(rng.uniform(0.04, 0.09))
        f0 = rng.uniform(280.0, 720.0)
        bub = _sweep_osc(bn, f0, f0 * rng.uniform(1.4, 2.1), "sine")
        _env_ar_power(bub, 0.008, 2.0)
        _mix_into(buf, bub, off, rng.uniform(0.10, 0.24))
    _soft_clip(buf, 1.8)
    _normalize(buf, 0.90)
    return buf


# ---------------------------------------------------------------------------
# STRUCTURES / UNITS (14)
# ---------------------------------------------------------------------------

def sfx_build_place(rng: random.Random) -> array.array:
    n = _sec(0.58)
    buf = _zeros(n)
    thud = _sweep_osc(_sec(0.32), 140.0, 36.0, "sine", decay=11.0)
    _mix_into(buf, thud, 0, 0.95)
    crunch = _onepole_lp(_pink_noise(_sec(0.26), rng), 900.0)
    _env_exp(crunch, 0.003, 14.0)
    _mix_into(buf, crunch, 0, 0.75)
    lock = _fm_tone(_sec(0.14), 520.0, 260.0, 2.5, decay=28.0)
    _mix_into(buf, lock, _sec(0.10), 0.35)
    _add_tone(buf, 0.16, 0.12, 880.0, 1175.0, "tri", gain=0.22, attack_s=0.004, release_pow=2.0)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.92)
    return buf


def sfx_build_construct(rng: random.Random) -> array.array:
    n = _sec(1.15)
    buf = _zeros(n)
    for k in range(3):
        off = _sec(k * 0.30)
        hit = _sweep_osc(_sec(0.14), 190.0, 62.0, "tri", decay=22.0)
        _mix_into(buf, hit, off, 0.65)
        clink = _fm_tone(_sec(0.12), 1240.0 + k * 90.0, 410.0, 3.0, decay=30.0)
        _mix_into(buf, clink, off, 0.28)
    spark = _onepole_hp(_white_noise(_sec(0.45), rng), 3200.0)
    for i in range(len(spark)):
        spark[i] *= 0.25 if rng.random() > 0.25 else 1.0
    _env_ar_power(spark, 0.04, 1.8)
    _mix_into(buf, spark, _sec(0.16), 0.26)
    _soft_clip(buf, 1.7)
    _normalize(buf, 0.88)
    return buf


def sfx_build_sell(rng: random.Random) -> array.array:
    n = _sec(0.68)
    buf = _zeros(n)
    hiss = _biquad_bp_sweep(_white_noise(_sec(0.32), rng), 2600.0, 700.0, q=1.5)
    _env_ar_power(hiss, 0.02, 1.9)
    _mix_into(buf, hiss, 0, 0.35)
    _add_tone(buf, 0.06, 0.16, 1320.0, 1320.0, "sine", gain=0.40, attack_s=0.004, release_pow=2.4)
    _add_tone(buf, 0.16, 0.24, 1760.0, 1760.0, "sine", gain=0.42, attack_s=0.004, release_pow=2.4)
    _add_tone(buf, 0.24, 0.30, 2640.0, 2640.0, "tri", gain=0.22, attack_s=0.004, release_pow=2.6)
    _soft_clip(buf, 1.5)
    _normalize(buf, 0.88)
    return buf


def sfx_build_collapse(rng: random.Random) -> array.array:
    n = _sec(1.85)
    buf = _zeros(n)
    groan = _sweep_osc(_sec(0.65), 115.0, 48.0, "saw", decay=2.8)
    _mix_into(buf, _onepole_lp(groan, 260.0), 0, 0.55)
    for k in range(6):
        off = _sec(0.12 + k * 0.18 + rng.uniform(-0.03, 0.04))
        cn = _sec(rng.uniform(0.35, 0.65))
        crunch = _onepole_lp_sweep(_pink_noise(cn, rng), rng.uniform(1200.0, 2200.0), 110.0)
        _env_exp(crunch, 0.005, rng.uniform(4.2, 6.5))
        _mix_into(buf, crunch, off, rng.uniform(0.55, 0.90))
        thud = _sweep_osc(cn, rng.uniform(85.0, 125.0), 22.0, "sine", decay=5.5)
        _mix_into(buf, thud, off, rng.uniform(0.42, 0.68))
    _soft_clip(buf, 2.3)
    _normalize(buf, 0.94)
    return buf


def sfx_veh_move(rng: random.Random) -> array.array:
    n = _sec(1.30)
    buf = _zeros(n)
    inv_sr = 1.0 / SR
    sin = math.sin
    for i in range(n):
        t = i * inv_sr
        f = 54.0 + 18.0 * sin(TWO_PI * 0.8 * t)
        chug = 0.65 + 0.35 * sin(TWO_PI * 11.5 * t)
        p = (t * f) % 1.0
        saw = 2.0 * p - 1.0
        buf[i] = (saw * 0.55 + sin(TWO_PI * f * 0.5 * t) * 0.45) * chug
    buf = _onepole_lp(buf, 280.0)
    rumble = _onepole_lp(_pink_noise(n, rng), 180.0)
    _mix_into(buf, rumble, 0, 0.45)
    _apply_fade(buf, 0.05, 0.08)
    _soft_clip(buf, 1.8)
    _normalize(buf, 0.82)
    return buf


def sfx_tank_move(rng: random.Random) -> array.array:
    n = _sec(1.40)
    buf = sfx_veh_move(rng)
    # Resize to 1.40s if needed
    out = _zeros(n)
    _mix_into(out, buf, 0, 0.90)
    # Tread clatter
    clatter = _biquad_bp(_white_noise(n, rng), 680.0, q=1.8)
    inv_sr = 1.0 / SR
    for i in range(n):
        t = i * inv_sr
        clatter[i] *= (0.35 + 0.65 * max(0.0, math.sin(TWO_PI * 9.0 * t))) ** 2
    _mix_into(out, clatter, 0, 0.36)
    _apply_fade(out, 0.05, 0.08)
    _soft_clip(out, 1.9)
    _normalize(out, 0.84)
    return out


def sfx_heli_rotor(rng: random.Random) -> array.array:
    n = _sec(1.40)
    buf = _onepole_lp(_white_noise(n, rng), 520.0)
    inv_sr = 1.0 / SR
    sin = math.sin
    for i in range(n):
        t = i * inv_sr
        blade = 0.20 + 0.80 * (0.5 + 0.5 * sin(TWO_PI * 13.5 * t)) ** 2.4
        buf[i] *= blade
    turbine = _sweep_osc(n, 480.0, 495.0, "sine")
    _mix_into(buf, turbine, 0, 0.12)
    _apply_fade(buf, 0.05, 0.08)
    _soft_clip(buf, 1.6)
    _normalize(buf, 0.84)
    return buf


def sfx_jet_flyby(rng: random.Random) -> array.array:
    n = _sec(1.80)
    buf = _zeros(n)
    half = n // 2
    n1 = _biquad_bp_sweep(_pink_noise(half, rng), 380.0, 2600.0, q=0.8)
    n2 = _biquad_bp_sweep(_pink_noise(n - half, rng), 2600.0, 260.0, q=0.8)
    _mix_into(buf, n1, 0, 1.0)
    _mix_into(buf, n2, half, 1.0)
    # Bell envelope peaking slightly past center
    for i in range(n):
        u = i / max(1, n - 1)
        buf[i] *= math.sin(math.pi * (u ** 0.85)) ** 1.7
    whine = _sweep_osc(n, 920.0, 310.0, "sine")
    for i in range(n):
        u = i / max(1, n - 1)
        whine[i] *= math.sin(math.pi * u) ** 2.2
    _mix_into(buf, whine, 0, 0.22)
    _soft_clip(buf, 1.8)
    _normalize(buf, 0.90)
    return buf


def sfx_dozer_work(rng: random.Random) -> array.array:
    n = _sec(1.25)
    buf = sfx_veh_move(rng)
    out = _zeros(n)
    _mix_into(out, buf, 0, 0.72)
    scrape = _biquad_bp_sweep(_white_noise(n, rng), 520.0, 1380.0, q=1.6)
    _env_ar_power(scrape, 0.08, 1.5)
    _mix_into(out, scrape, 0, 0.48)
    _apply_fade(out, 0.04, 0.08)
    _soft_clip(out, 1.8)
    _normalize(out, 0.85)
    return out


def sfx_supply_pickup(rng: random.Random) -> array.array:
    n = _sec(0.45)
    buf = _zeros(n)
    latch = _fm_tone(_sec(0.08), 580.0, 240.0, 2.2, decay=35.0)
    _mix_into(buf, latch, 0, 0.35)
    _add_tone(buf, 0.04, 0.14, 660.0, 880.0, "sine", gain=0.45, attack_s=0.005, release_pow=2.2)
    _add_tone(buf, 0.12, 0.22, 990.0, 1320.0, "tri", gain=0.35, attack_s=0.005, release_pow=2.4)
    _soft_clip(buf, 1.5)
    _normalize(buf, 0.86)
    return buf


def sfx_supply_drop(rng: random.Random) -> array.array:
    n = _sec(0.55)
    buf = _zeros(n)
    thud = _sweep_osc(_sec(0.22), 145.0, 42.0, "sine", decay=16.0)
    _mix_into(buf, thud, 0, 0.78)
    hiss = _biquad_bp_sweep(_white_noise(_sec(0.24), rng), 2100.0, 800.0, q=1.4)
    _env_exp(hiss, 0.004, 14.0)
    _mix_into(buf, hiss, _sec(0.03), 0.32)
    _add_tone(buf, 0.08, 0.20, 880.0, 660.0, "sine", gain=0.35, attack_s=0.005, release_pow=2.3)
    _soft_clip(buf, 1.7)
    _normalize(buf, 0.88)
    return buf


def sfx_repair(rng: random.Random) -> array.array:
    n = _sec(0.72)
    buf = _zeros(n)
    arc = _onepole_hp(_white_noise(_sec(0.32), rng), 2600.0)
    for i in range(len(arc)):
        arc[i] *= 0.25 if rng.random() > 0.35 else 1.0
    _env_ar_power(arc, 0.015, 1.6)
    _mix_into(buf, arc, 0, 0.42)
    for k in range(4):
        tick = _fm_tone(_sec(0.05), 1450.0 + k * 140.0, 620.0, 2.5, decay=45.0)
        _mix_into(buf, tick, _sec(0.08 + k * 0.095), 0.30)
    _add_tone(buf, 0.26, 0.30, 523.25, 783.99, "tri", gain=0.26, attack_s=0.01, release_pow=2.1)
    _soft_clip(buf, 1.6)
    _normalize(buf, 0.86)
    return buf


def sfx_capture(rng: random.Random) -> array.array:
    n = _sec(0.88)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.24, 523.25, 523.25, "tri", gain=0.45, attack_s=0.008, release_pow=1.8)
    _add_tone(buf, 0.14, 0.24, 659.25, 659.25, "tri", gain=0.45, attack_s=0.008, release_pow=1.8)
    _add_tone(buf, 0.28, 0.52, 783.99, 783.99, "saw", gain=0.24, attack_s=0.012, release_pow=2.0)
    _add_tone(buf, 0.28, 0.52, 1046.50, 1046.50, "sine", gain=0.38, attack_s=0.008, release_pow=2.0)
    buf = _onepole_lp(buf, 3400.0)
    _add_delay(buf, 0.12, feedback=0.25, mix=0.20)
    _soft_clip(buf, 1.6)
    _normalize(buf, 0.89)
    return buf


def sfx_crate_pickup(rng: random.Random) -> array.array:
    n = _sec(0.75)
    buf = _zeros(n)
    notes = (587.33, 783.99, 987.77, 1174.66)
    for idx, f in enumerate(notes):
        _add_tone(buf, idx * 0.075, 0.36, f, f, "sine", gain=0.36, attack_s=0.004, release_pow=2.5)
        _add_tone(buf, idx * 0.075, 0.22, f * 2.0, f * 2.0, "tri", gain=0.14, attack_s=0.004, release_pow=2.8)
    _add_delay(buf, 0.11, feedback=0.28, mix=0.22)
    _soft_clip(buf, 1.5)
    _normalize(buf, 0.88)
    return buf


# ---------------------------------------------------------------------------
# UI / HUD / SYSTEM (24)
# ---------------------------------------------------------------------------

def sfx_ui_click(rng: random.Random) -> array.array:
    n = _sec(0.06)
    buf = _zeros(n)
    snap = _biquad_bp(_white_noise(n, rng), 2600.0, q=2.5)
    _env_exp(snap, 0.0008, 85.0)
    _mix_into(buf, snap, 0, 0.65)
    ping = _sweep_osc(n, 1400.0, 620.0, "sine", decay=70.0)
    _mix_into(buf, ping, 0, 0.55)
    _normalize(buf, 0.78)
    return buf


def sfx_ui_disabled(rng: random.Random) -> array.array:
    n = _sec(0.22)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.08, 195.0, 165.0, "square", gain=0.28, attack_s=0.003, release_pow=1.8)
    _add_tone(buf, 0.09, 0.11, 155.0, 125.0, "square", gain=0.28, attack_s=0.003, release_pow=1.8)
    buf = _onepole_lp(buf, 950.0)
    _normalize(buf, 0.78)
    return buf


def sfx_ui_hover(rng: random.Random) -> array.array:
    n = _sec(0.035)
    buf = _sweep_osc(n, 2400.0, 1900.0, "sine", decay=110.0)
    _apply_fade(buf, 0.002, 0.012)
    _normalize(buf, 0.45)
    return buf


def sfx_ui_combo(rng: random.Random) -> array.array:
    n = _sec(0.11)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.04, 1180.0, 1420.0, "sine", gain=0.45, attack_s=0.002, release_pow=2.0)
    _add_tone(buf, 0.045, 0.055, 1620.0, 1780.0, "sine", gain=0.38, attack_s=0.002, release_pow=2.2)
    _normalize(buf, 0.76)
    return buf


def sfx_ui_type(rng: random.Random) -> array.array:
    n = _sec(0.04)
    buf = _biquad_bp(_white_noise(n, rng), 3400.0, q=3.2)
    _env_exp(buf, 0.0008, 120.0)
    click = _sweep_osc(n, 1900.0, 900.0, "tri", decay=110.0)
    _mix_into(buf, click, 0, 0.35)
    _normalize(buf, 0.70)
    return buf


def sfx_ui_score_tick(rng: random.Random) -> array.array:
    n = _sec(0.05)
    buf = _sweep_osc(n, 1760.0, 1760.0, "sine", decay=65.0)
    _apply_fade(buf, 0.001, 0.015)
    _normalize(buf, 0.65)
    return buf


def sfx_ui_score_pic(rng: random.Random) -> array.array:
    n = _sec(0.32)
    buf = _zeros(n)
    whoosh = _biquad_bp_sweep(_white_noise(_sec(0.18), rng), 700.0, 2800.0, q=1.8)
    _env_ar_power(whoosh, 0.02, 1.8)
    _mix_into(buf, whoosh, 0, 0.35)
    _add_tone(buf, 0.06, 0.22, 660.0, 990.0, "tri", gain=0.45, attack_s=0.006, release_pow=2.3)
    _normalize(buf, 0.80)
    return buf


def sfx_ui_transition(rng: random.Random) -> array.array:
    n = _sec(0.50)
    buf = _zeros(n)
    whoosh = _biquad_bp_sweep(_pink_noise(n, rng), 340.0, 2600.0, q=1.4)
    _env_ar_power(whoosh, 0.14, 1.9)
    _mix_into(buf, whoosh, 0, 0.85)
    sweep = _sweep_osc(n, 160.0, 520.0, "sine")
    _env_ar_power(sweep, 0.12, 2.0)
    _mix_into(buf, sweep, 0, 0.25)
    _soft_clip(buf, 1.5)
    _normalize(buf, 0.82)
    return buf


def sfx_ui_comm_in(rng: random.Random) -> array.array:
    n = _sec(0.42)
    buf = _zeros(n)
    sq = _biquad_bp(_white_noise(_sec(0.06), rng), 2100.0, q=2.0)
    _env_exp(sq, 0.001, 45.0)
    _mix_into(buf, sq, 0, 0.45)
    _add_tone(buf, 0.05, 0.12, 1046.5, 1046.5, "sine", gain=0.50, attack_s=0.003, release_pow=1.8)
    _add_tone(buf, 0.17, 0.18, 1567.98, 1567.98, "sine", gain=0.50, attack_s=0.003, release_pow=2.2)
    _normalize(buf, 0.85)
    return buf


def sfx_ui_comm_open(rng: random.Random) -> array.array:
    n = _sec(0.28)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.09, 880.0, 1320.0, "sine", gain=0.45, attack_s=0.003, release_pow=2.0)
    hiss = _biquad_bp(_white_noise(_sec(0.16), rng), 1800.0, q=1.8)
    _env_exp(hiss, 0.002, 16.0)
    _mix_into(buf, hiss, _sec(0.04), 0.22)
    _normalize(buf, 0.80)
    return buf


def sfx_ui_msg(rng: random.Random) -> array.array:
    n = _sec(0.32)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.12, 880.0, 880.0, "sine", gain=0.45, attack_s=0.004, release_pow=2.0)
    _add_tone(buf, 0.09, 0.20, 1174.66, 1174.66, "sine", gain=0.48, attack_s=0.004, release_pow=2.4)
    _normalize(buf, 0.82)
    return buf


def sfx_radar_alert(rng: random.Random) -> array.array:
    n = _sec(0.66)
    buf = _zeros(n)
    for k in range(2):
        off = k * 0.24
        _add_tone(buf, off, 0.14, 1320.0, 1180.0, "saw", gain=0.35, attack_s=0.004, release_pow=1.8)
        _add_tone(buf, off, 0.14, 2640.0, 2360.0, "sine", gain=0.16, attack_s=0.004, release_pow=2.0)
    buf = _onepole_lp(buf, 3600.0)
    _add_delay(buf, 0.14, feedback=0.22, mix=0.18)
    _soft_clip(buf, 1.7)
    _normalize(buf, 0.88)
    return buf


def sfx_money_deposit(rng: random.Random) -> array.array:
    n = _sec(0.36)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.12, 1318.51, 1318.51, "sine", gain=0.40, attack_s=0.003, release_pow=2.6)
    _add_tone(buf, 0.07, 0.25, 1975.53, 1975.53, "sine", gain=0.42, attack_s=0.003, release_pow=2.8)
    _add_tone(buf, 0.07, 0.18, 3951.07, 3951.07, "sine", gain=0.10, attack_s=0.003, release_pow=3.2)
    _normalize(buf, 0.82)
    return buf


def sfx_money_withdraw(rng: random.Random) -> array.array:
    n = _sec(0.32)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.11, 1174.66, 1174.66, "sine", gain=0.38, attack_s=0.003, release_pow=2.4)
    _add_tone(buf, 0.08, 0.20, 880.0, 880.0, "tri", gain=0.36, attack_s=0.003, release_pow=2.6)
    _normalize(buf, 0.78)
    return buf


def sfx_beacon_place(rng: random.Random) -> array.array:
    n = _sec(0.65)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.45, 1567.98, 1567.98, "sine", gain=0.45, attack_s=0.004, release_pow=2.5)
    _add_tone(buf, 0.05, 0.25, 783.99, 1046.50, "tri", gain=0.25, attack_s=0.004, release_pow=2.2)
    _add_delay(buf, 0.16, feedback=0.32, mix=0.28)
    _normalize(buf, 0.86)
    return buf


def sfx_beacon_fail(rng: random.Random) -> array.array:
    n = _sec(0.34)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.12, 620.0, 480.0, "tri", gain=0.42, attack_s=0.004, release_pow=1.8)
    _add_tone(buf, 0.13, 0.18, 420.0, 290.0, "saw", gain=0.28, attack_s=0.004, release_pow=2.0)
    buf = _onepole_lp(buf, 1800.0)
    _normalize(buf, 0.82)
    return buf


def sfx_promote(rng: random.Random) -> array.array:
    n = _sec(1.45)
    buf = _zeros(n)
    # Heroic brass-like triad fanfare (D4 - A4 - D5 - F#5)
    chord = (
        (0.00, 0.55, 293.66, 0.26),
        (0.10, 0.55, 440.00, 0.26),
        (0.22, 0.95, 587.33, 0.34),
        (0.30, 1.00, 739.99, 0.26),
        (0.30, 1.05, 880.00, 0.24),
    )
    for off, dur, freq, g in chord:
        _add_tone(buf, off, dur, freq, freq, "saw", gain=g, attack_s=0.03, release_pow=1.8)
        _add_tone(buf, off, dur, freq * 1.004, freq * 1.004, "tri", gain=g * 0.7, attack_s=0.03, release_pow=1.9)
    buf = _onepole_lp_sweep(buf, 900.0, 2900.0)
    shimmer = _onepole_hp(_white_noise(_sec(0.85), rng), 4500.0)
    _env_exp(shimmer, 0.02, 3.8)
    _mix_into(buf, shimmer, _sec(0.28), 0.18)
    _add_delay(buf, 0.18, feedback=0.30, mix=0.22)
    _soft_clip(buf, 1.6)
    _normalize(buf, 0.90)
    return buf


def sfx_rally_set(rng: random.Random) -> array.array:
    n = _sec(0.28)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.09, 784.0, 1175.0, "sine", gain=0.45, attack_s=0.003, release_pow=1.8)
    _add_tone(buf, 0.09, 0.14, 1568.0, 1318.5, "sine", gain=0.36, attack_s=0.003, release_pow=2.2)
    _normalize(buf, 0.80)
    return buf


def sfx_nocando(rng: random.Random) -> array.array:
    n = _sec(0.30)
    buf = _zeros(n)
    _add_tone(buf, 0.00, 0.11, 280.0, 220.0, "saw", gain=0.35, attack_s=0.004, release_pow=1.8)
    _add_tone(buf, 0.13, 0.14, 210.0, 155.0, "saw", gain=0.35, attack_s=0.004, release_pow=1.8)
    buf = _onepole_lp(buf, 1000.0)
    _normalize(buf, 0.82)
    return buf


def sfx_power_down(rng: random.Random) -> array.array:
    n = _sec(1.45)
    buf = _zeros(n)
    hum = _sweep_osc(n, 240.0, 34.0, "saw", decay=1.2)
    hum2 = _sweep_osc(n, 480.0, 68.0, "sine", decay=1.4)
    _mix_into(buf, _onepole_lp_sweep(hum, 1600.0, 140.0), 0, 0.72)
    _mix_into(buf, hum2, 0, 0.35)
    wind = _biquad_bp_sweep(_pink_noise(n, rng), 1100.0, 180.0, q=1.5)
    _env_exp(wind, 0.02, 1.8)
    _mix_into(buf, wind, 0, 0.42)
    _soft_clip(buf, 1.7)
    _normalize(buf, 0.88)
    return buf


def sfx_power_up(rng: random.Random) -> array.array:
    n = _sec(1.30)
    buf = _zeros(n)
    hum = _sweep_osc(n, 42.0, 280.0, "saw")
    hum2 = _sweep_osc(n, 84.0, 560.0, "sine")
    _env_ar_power(hum, 0.85, 2.2)
    _env_ar_power(hum2, 0.85, 2.2)
    _mix_into(buf, _onepole_lp_sweep(hum, 220.0, 2000.0), 0, 0.65)
    _mix_into(buf, hum2, 0, 0.32)
    _add_tone(buf, 0.84, 0.38, 880.0, 1174.66, "sine", gain=0.42, attack_s=0.008, release_pow=2.2)
    _soft_clip(buf, 1.7)
    _normalize(buf, 0.88)
    return buf


def sfx_superweapon_ready(rng: random.Random) -> array.array:
    n = _sec(1.85)
    buf = _zeros(n)
    # Deep ominous brass power-chord + rising lock tone
    for f in (73.42, 110.0, 146.83):
        _add_tone(buf, 0.00, 1.65, f, f, "saw", gain=0.22, attack_s=0.14, release_pow=1.7)
    buf = _onepole_lp_sweep(buf, 360.0, 1450.0)
    lock = _sweep_osc(_sec(1.1), 440.0, 1320.0, "sine")
    _env_ar_power(lock, 0.65, 2.4)
    _mix_into(buf, lock, _sec(0.15), 0.25)
    _add_tone(buf, 0.80, 0.60, 1320.0, 1320.0, "tri", gain=0.28, attack_s=0.008, release_pow=2.2)
    _add_delay(buf, 0.24, feedback=0.35, mix=0.25)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.92)
    return buf


def sfx_superweapon_launch(rng: random.Random) -> array.array:
    n = _sec(1.90)
    buf = _zeros(n)
    for k in range(3):
        off = k * 0.42
        klax = _sweep_osc(_sec(0.32), 680.0, 1020.0, "saw")
        _env_ar_power(klax, 0.03, 1.4)
        _mix_into(buf, _onepole_lp(klax, 2200.0), _sec(off), 0.55)
    thud = _sweep_osc(_sec(0.65), 120.0, 26.0, "sine", decay=4.5)
    _mix_into(buf, thud, _sec(0.05), 0.72)
    _add_delay(buf, 0.20, feedback=0.30, mix=0.24)
    _soft_clip(buf, 2.1)
    _normalize(buf, 0.93)
    return buf


def sfx_superweapon_detect(rng: random.Random) -> array.array:
    n = _sec(1.75)
    buf = _zeros(n)
    for k in range(3):
        off = k * 0.48
        siren = _sweep_osc(_sec(0.36), 1480.0, 820.0, "saw")
        _env_ar_power(siren, 0.02, 1.6)
        _mix_into(buf, _onepole_lp(siren, 2800.0), _sec(off), 0.48)
        ping = _sweep_osc(_sec(0.30), 2200.0, 1980.0, "sine", decay=7.5)
        _mix_into(buf, ping, _sec(off), 0.24)
    _add_delay(buf, 0.22, feedback=0.32, mix=0.24)
    _soft_clip(buf, 1.9)
    _normalize(buf, 0.91)
    return buf


# ---------------------------------------------------------------------------
# Registry & generator entry point
# ---------------------------------------------------------------------------

SFX_GENERATORS: dict[str, tuple[str, Callable[[random.Random], array.array]]] = {
    # Weapons (15)
    "sfx_rifle": ("weapon", sfx_rifle),
    "sfx_mg_burst": ("weapon", sfx_mg_burst),
    "sfx_gatling_shot": ("weapon", sfx_gatling_shot),
    "sfx_sniper": ("weapon", sfx_sniper),
    "sfx_cannon_light": ("weapon", sfx_cannon_light),
    "sfx_cannon_heavy": ("weapon", sfx_cannon_heavy),
    "sfx_cannon_dual": ("weapon", sfx_cannon_dual),
    "sfx_artillery": ("weapon", sfx_artillery),
    "sfx_rocket_launch": ("weapon", sfx_rocket_launch),
    "sfx_missile_launch": ("weapon", sfx_missile_launch),
    "sfx_flame_burst": ("weapon", sfx_flame_burst),
    "sfx_laser_zap": ("weapon", sfx_laser_zap),
    "sfx_beam_hum": ("weapon", sfx_beam_hum),
    "sfx_emp_pulse": ("weapon", sfx_emp_pulse),
    "sfx_scud_launch": ("weapon", sfx_scud_launch),
    # Impacts / Explosions (8)
    "sfx_hit_bullet": ("impact", sfx_hit_bullet),
    "sfx_hit_armor": ("impact", sfx_hit_armor),
    "sfx_expl_small": ("explosion", sfx_expl_small),
    "sfx_expl_med": ("explosion", sfx_expl_med),
    "sfx_expl_large": ("explosion", sfx_expl_large),
    "sfx_expl_nuke": ("explosion", sfx_expl_nuke),
    "sfx_expl_beam": ("explosion", sfx_expl_beam),
    "sfx_expl_chem": ("explosion", sfx_expl_chem),
    # Structures / Units (14)
    "sfx_build_place": ("structure", sfx_build_place),
    "sfx_build_construct": ("structure", sfx_build_construct),
    "sfx_build_sell": ("structure", sfx_build_sell),
    "sfx_build_collapse": ("structure", sfx_build_collapse),
    "sfx_veh_move": ("unit", sfx_veh_move),
    "sfx_tank_move": ("unit", sfx_tank_move),
    "sfx_heli_rotor": ("unit", sfx_heli_rotor),
    "sfx_jet_flyby": ("unit", sfx_jet_flyby),
    "sfx_dozer_work": ("unit", sfx_dozer_work),
    "sfx_supply_pickup": ("unit", sfx_supply_pickup),
    "sfx_supply_drop": ("unit", sfx_supply_drop),
    "sfx_repair": ("unit", sfx_repair),
    "sfx_capture": ("unit", sfx_capture),
    "sfx_crate_pickup": ("unit", sfx_crate_pickup),
    # UI / HUD / System (24)
    "sfx_ui_click": ("ui", sfx_ui_click),
    "sfx_ui_disabled": ("ui", sfx_ui_disabled),
    "sfx_ui_hover": ("ui", sfx_ui_hover),
    "sfx_ui_combo": ("ui", sfx_ui_combo),
    "sfx_ui_type": ("ui", sfx_ui_type),
    "sfx_ui_score_tick": ("ui", sfx_ui_score_tick),
    "sfx_ui_score_pic": ("ui", sfx_ui_score_pic),
    "sfx_ui_transition": ("ui", sfx_ui_transition),
    "sfx_ui_comm_in": ("ui", sfx_ui_comm_in),
    "sfx_ui_comm_open": ("ui", sfx_ui_comm_open),
    "sfx_ui_msg": ("ui", sfx_ui_msg),
    "sfx_radar_alert": ("ui", sfx_radar_alert),
    "sfx_money_deposit": ("ui", sfx_money_deposit),
    "sfx_money_withdraw": ("ui", sfx_money_withdraw),
    "sfx_beacon_place": ("ui", sfx_beacon_place),
    "sfx_beacon_fail": ("ui", sfx_beacon_fail),
    "sfx_promote": ("ui", sfx_promote),
    "sfx_rally_set": ("ui", sfx_rally_set),
    "sfx_nocando": ("ui", sfx_nocando),
    "sfx_power_down": ("ui", sfx_power_down),
    "sfx_power_up": ("ui", sfx_power_up),
    "sfx_superweapon_ready": ("ui", sfx_superweapon_ready),
    "sfx_superweapon_launch": ("ui", sfx_superweapon_launch),
    "sfx_superweapon_detect": ("ui", sfx_superweapon_detect),
}


def generate_all(out_dir: Path) -> dict:
    """Generate all procedural SFX mono 22050 Hz 16-bit PCM WAVs into out_dir."""
    sounds_dir = Path(out_dir) / "Data" / "Audio" / "Sounds"
    sounds_dir.mkdir(parents=True, exist_ok=True)
    generated: list[dict] = []
    for idx, (name, (category, fn)) in enumerate(SFX_GENERATORS.items()):
        rng = random.Random(1000 + idx * 7919)
        buf = fn(rng)
        _apply_fade(buf, 0.001, 0.012)
        out_path = sounds_dir / f"{name}.wav"
        _write_wav(out_path, buf)
        generated.append({
            "name": name,
            "filename": out_path.name,
            "relpath": f"Data/Audio/Sounds/{out_path.name}",
            "category": category,
            "duration_s": round(len(buf) / SR, 3),
        })
    return {
        "count": len(generated),
        "sample_rate": SR,
        "channels": 1,
        "sample_width_bits": 16,
        "files": [g["filename"] for g in generated],
        "events": generated,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate procedural SFX WAV files.")
    parser.add_argument("--out", required=True, help="Output asset root directory.")
    args = parser.parse_args()
    res = generate_all(Path(args.out))
    print(f"Generated {res['count']} SFX WAV files into {Path(args.out) / 'Data/Audio/Sounds'}")


if __name__ == "__main__":
    main()
