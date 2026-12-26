"""INI data suite generator for OpenCommand: Vanguard.

Produces the complete 71+ startup INI suite (plus Object/*.ini and Credits.ini)
with exact field spellings verified against the repository's C++ FieldParse tables.
"""

from .gen_ini import generate_all

__all__ = ["generate_all"]
