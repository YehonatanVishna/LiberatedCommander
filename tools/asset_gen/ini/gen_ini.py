"""Master entry point for generating the OpenCommand: Vanguard INI data suite.

Usage:
    python3 -m tools.asset_gen.ini.gen_ini --out <dir>
"""

import argparse
from pathlib import Path
from typing import Dict

from .gen_ini_combat import get_combat_ini_files
from .gen_ini_core import get_core_ini_files
from .gen_ini_objects import get_object_ini_files


def collect_all_ini_files() -> Dict[str, str]:
    """Collect all INI files (relative path -> content)."""
    files: Dict[str, str] = {}
    files.update(get_core_ini_files())
    files.update(get_combat_ini_files())
    files.update(get_object_ini_files())
    return files


def generate_all(out_dir: Path) -> dict:
    """Write every INI file under out_dir and return a generation summary."""
    out_dir = Path(out_dir)
    files = collect_all_ini_files()
    written = []
    total_bytes = 0
    for rel_path, content in sorted(files.items()):
        target = out_dir / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        data = content.encode("utf-8")
        target.write_bytes(data)
        written.append(rel_path)
        total_bytes += len(data)
    return {
        "count": len(written),
        "total_bytes": total_bytes,
        "files": written,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate OpenCommand: Vanguard INI suite")
    parser.add_argument("--out", required=True, type=Path, help="Output root directory")
    args = parser.parse_args()
    summary = generate_all(args.out)
    print(f"Generated {summary['count']} INI files ({summary['total_bytes']} bytes) in {args.out}")


if __name__ == "__main__":
    main()
