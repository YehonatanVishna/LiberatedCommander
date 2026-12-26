"""Procedural audio, radio voice, and music generation for OpenCommand: Vanguard."""

from pathlib import Path

from . import gen_music, gen_sfx, gen_voices


def generate_all(out_dir: Path) -> dict:
    """Generate all SFX, voice clips, and music tracks into out_dir."""
    out_path = Path(out_dir)
    return {
        "sfx": gen_sfx.generate_all(out_path),
        "voices": gen_voices.generate_all(out_path),
        "music": gen_music.generate_all(out_path),
    }


__all__ = ["gen_sfx", "gen_voices", "gen_music", "generate_all"]
