"""Clean-room SAGE Script (.scb) binary writer and reader.

Chunk versions, parameter encodings, condition/action enum IDs, and internal
names verified directly against:
  GeneralsMD/Code/GameEngine/Include/GameLogic/Scripts.h
  GeneralsMD/Code/GameEngine/Source/GameLogic/ScriptEngine/Scripts.cpp
  GeneralsMD/Code/GameEngine/Source/GameLogic/ScriptEngine/ScriptEngine.cpp
  GeneralsMD/Code/GameEngine/Source/GameLogic/System/GameLogic.cpp
  Core/GameEngine/Source/GameLogic/Map/SidesList.cpp
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Mapping, Optional, Sequence, Tuple, Union

from .datachunk import DataChunkReader, DataChunkWriter, DictLike

# Versions from Scripts.cpp:142-158
K_SCRIPT_LIST_DATA_VERSION_1 = 1
K_SCRIPT_GROUP_DATA_VERSION_1 = 1
K_SCRIPT_GROUP_DATA_VERSION_2 = 2
K_SCRIPT_DATA_VERSION_1 = 1
K_SCRIPT_DATA_VERSION_2 = 2
K_SCRIPT_OR_CONDITION_DATA_VERSION_1 = 1
K_SCRIPT_ACTION_VERSION_1 = 1
K_SCRIPT_ACTION_VERSION_2 = 2
K_SCRIPT_CONDITION_VERSION_1 = 1
K_SCRIPT_CONDITION_VERSION_2 = 2
K_SCRIPT_CONDITION_VERSION_3 = 3
K_SCRIPT_CONDITION_VERSION_4 = 4
# Auto-incremented right after K_SCRIPT_CONDITION_VERSION_4 in Scripts.cpp enum!
K_SCRIPTS_DATA_VERSION_1 = 5

K_PLAYERS_NAMES_FOR_SCRIPTS_VERSION_2 = 2
K_SCRIPT_TEAMS_VERSION_1 = 1


class ParamType:
    """Exact ``Parameter::ParameterType`` enum values from Scripts.h:713."""

    INT = 0
    REAL = 1
    SCRIPT = 2
    TEAM = 3
    COUNTER = 4
    FLAG = 5
    COMPARISON = 6
    WAYPOINT = 7
    BOOLEAN = 8
    TRIGGER_AREA = 9
    TEXT_STRING = 10
    SIDE = 11
    SOUND = 12
    SCRIPT_SUBROUTINE = 13
    UNIT = 14
    OBJECT_TYPE = 15
    COORD3D = 16
    ANGLE = 17
    TEAM_STATE = 18
    RELATION = 19
    AI_MOOD = 20
    DIALOG = 21
    MUSIC = 22
    MOVIE = 23
    WAYPOINT_PATH = 24
    LOCALIZED_TEXT = 25
    BRIDGE = 26
    KIND_OF_PARAM = 27
    ATTACK_PRIORITY_SET = 28
    RADAR_EVENT_TYPE = 29
    SPECIAL_POWER = 30
    SCIENCE = 31
    UPGRADE = 32
    COMMANDBUTTON_ABILITY = 33
    BOUNDARY = 34
    BUILDABLE = 35
    SURFACES_ALLOWED = 36
    SHAKE_INTENSITY = 37
    COMMAND_BUTTON = 38
    FONT_NAME = 39
    OBJECT_STATUS = 40
    COMMANDBUTTON_ALL_ABILITIES = 41
    SKIRMISH_WAYPOINT_PATH = 42
    COLOR = 43
    EMOTICON = 44
    OBJECT_PANEL_FLAG = 45
    FACTION_NAME = 46
    OBJECT_TYPE_LIST = 47
    REVEALNAME = 48
    SCIENCE_AVAILABILITY = 49
    LEFT_OR_RIGHT = 50
    PERCENT = 51


class Comparison:
    """Exact comparison enum values from Scripts.h:773."""

    LESS_THAN = 0
    LESS_EQUAL = 1
    EQUAL = 2
    GREATER_EQUAL = 3
    GREATER = 4
    NOT_EQUAL = 5


class CondType:
    """Exact ``Condition::ConditionType`` enum values verified from Scripts.h."""

    CONDITION_FALSE = 0
    COUNTER = 1
    FLAG = 2
    CONDITION_TRUE = 3
    MULTIPLAYER_ALLIED_VICTORY = 43
    MULTIPLAYER_ALLIED_DEFEAT = 44
    MULTIPLAYER_PLAYER_DEFEAT = 45


COND_INTERNAL_NAMES: Dict[int, str] = {
    CondType.CONDITION_FALSE: "CONDITION_FALSE",
    CondType.COUNTER: "COUNTER",
    CondType.FLAG: "FLAG",
    CondType.CONDITION_TRUE: "CONDITION_TRUE",
    CondType.MULTIPLAYER_ALLIED_VICTORY: "MULTIPLAYER_ALLIED_VICTORY",
    CondType.MULTIPLAYER_ALLIED_DEFEAT: "MULTIPLAYER_ALLIED_DEFEAT",
    CondType.MULTIPLAYER_PLAYER_DEFEAT: "MULTIPLAYER_PLAYER_DEFEAT",
}


class ActionType:
    """Exact ``ScriptAction::ScriptActionType`` enum values verified from Scripts.h."""

    VICTORY = 3
    DEFEAT = 4
    NO_OP = 5
    ENABLE_SCRIPT = 8
    DISABLE_SCRIPT = 9
    CALL_SUBROUTINE = 10
    TEAM_ATTACK_TEAM = 33
    MAP_REVEAL_ALL_PERM = 229
    LOCALDEFEAT = 295


ACTION_INTERNAL_NAMES: Dict[int, str] = {
    ActionType.VICTORY: "VICTORY",
    ActionType.DEFEAT: "DEFEAT",
    ActionType.NO_OP: "NO_OP",
    ActionType.ENABLE_SCRIPT: "ENABLE_SCRIPT",
    ActionType.DISABLE_SCRIPT: "DISABLE_SCRIPT",
    ActionType.CALL_SUBROUTINE: "CALL_SUBROUTINE",
    ActionType.TEAM_ATTACK_TEAM: "TEAM_ATTACK_TEAM",
    ActionType.MAP_REVEAL_ALL_PERM: "MAP_REVEAL_ALL_PERM",
    ActionType.LOCALDEFEAT: "LOCALDEFEAT",
}


@dataclass
class ScriptParam:
    param_type: int
    int_val: int = 0
    real_val: float = 0.0
    string_val: str = ""
    coord: Tuple[float, float, float] = (0.0, 0.0, 0.0)

    def write(self, writer: DataChunkWriter) -> None:
        writer.write_int(self.param_type)
        if self.param_type == ParamType.COORD3D:
            writer.write_real(self.coord[0])
            writer.write_real(self.coord[1])
            writer.write_real(self.coord[2])
        else:
            writer.write_int(self.int_val)
            writer.write_real(self.real_val)
            writer.write_ascii(self.string_val)

    @classmethod
    def read(cls, reader: DataChunkReader) -> "ScriptParam":
        ptype = reader.read_int()
        if ptype == ParamType.COORD3D:
            x, y, z = reader.read_real(), reader.read_real(), reader.read_real()
            return cls(param_type=ptype, coord=(x, y, z))
        iv = reader.read_int()
        rv = reader.read_real()
        sv = reader.read_ascii()
        return cls(param_type=ptype, int_val=iv, real_val=rv, string_val=sv)


@dataclass
class ScriptCondition:
    condition_type: int
    params: List[ScriptParam] = field(default_factory=list)
    internal_name: Optional[str] = None

    def resolved_name(self) -> str:
        if self.internal_name:
            return self.internal_name
        return COND_INTERNAL_NAMES.get(self.condition_type, "CONDITION_FALSE")

    def write(self, writer: DataChunkWriter) -> None:
        writer.begin_chunk("Condition", K_SCRIPT_CONDITION_VERSION_4)
        writer.write_int(self.condition_type)
        writer.write_name_key(self.resolved_name())
        writer.write_int(len(self.params))
        for p in self.params:
            p.write(writer)
        writer.end_chunk()


@dataclass
class ScriptAction:
    action_type: int
    params: List[ScriptParam] = field(default_factory=list)
    internal_name: Optional[str] = None

    def resolved_name(self) -> str:
        if self.internal_name:
            return self.internal_name
        return ACTION_INTERNAL_NAMES.get(self.action_type, "NO_OP")

    def write(self, writer: DataChunkWriter, chunk_label: str = "ScriptAction") -> None:
        writer.begin_chunk(chunk_label, K_SCRIPT_ACTION_VERSION_2)
        writer.write_int(self.action_type)
        writer.write_name_key(self.resolved_name())
        writer.write_int(len(self.params))
        for p in self.params:
            p.write(writer)
        writer.end_chunk()


@dataclass
class Script:
    name: str
    conditions: List[List[ScriptCondition]] = field(default_factory=list)  # list of OrCondition (each is AND list)
    actions: List[ScriptAction] = field(default_factory=list)
    actions_false: List[ScriptAction] = field(default_factory=list)
    comment: str = ""
    condition_comment: str = ""
    action_comment: str = ""
    is_active: bool = True
    is_one_shot: bool = True
    easy: bool = True
    normal: bool = True
    hard: bool = True
    is_subroutine: bool = False
    delay_seconds: int = 0

    def write(self, writer: DataChunkWriter) -> None:
        writer.begin_chunk("Script", K_SCRIPT_DATA_VERSION_2)
        writer.write_ascii(self.name)
        writer.write_ascii(self.comment)
        writer.write_ascii(self.condition_comment)
        writer.write_ascii(self.action_comment)
        writer.write_bool(self.is_active)
        writer.write_bool(self.is_one_shot)
        writer.write_bool(self.easy)
        writer.write_bool(self.normal)
        writer.write_bool(self.hard)
        writer.write_bool(self.is_subroutine)
        writer.write_int(self.delay_seconds)
        for and_list in self.conditions:
            writer.begin_chunk("OrCondition", K_SCRIPT_OR_CONDITION_DATA_VERSION_1)
            for cond in and_list:
                cond.write(writer)
            writer.end_chunk()
        for act in self.actions:
            act.write(writer, "ScriptAction")
        for act in self.actions_false:
            act.write(writer, "ScriptActionFalse")
        writer.end_chunk()


@dataclass
class ScriptGroup:
    name: str
    scripts: List[Script] = field(default_factory=list)
    is_active: bool = True
    is_subroutine: bool = False

    def write(self, writer: DataChunkWriter) -> None:
        writer.begin_chunk("ScriptGroup", K_SCRIPT_GROUP_DATA_VERSION_2)
        writer.write_ascii(self.name)
        writer.write_bool(self.is_active)
        writer.write_bool(self.is_subroutine)
        for s in self.scripts:
            s.write(writer)
        writer.end_chunk()


@dataclass
class ScriptList:
    scripts: List[Script] = field(default_factory=list)
    groups: List[ScriptGroup] = field(default_factory=list)

    def write(self, writer: DataChunkWriter) -> None:
        writer.begin_chunk("ScriptList", K_SCRIPT_LIST_DATA_VERSION_1)
        for s in self.scripts:
            s.write(writer)
        for g in self.groups:
            g.write(writer)
        writer.end_chunk()


@dataclass
class TeamDict:
    name: str
    owner: str
    is_singleton: bool = True
    extra: Dict[str, object] = field(default_factory=dict)

    def to_dict(self) -> Dict[str, object]:
        d: Dict[str, object] = {
            "teamName": self.name,
            "teamOwner": self.owner,
            "teamIsSingleton": self.is_singleton,
        }
        d.update(self.extra)
        return d


def write_player_scripts_chunk(writer: DataChunkWriter, script_lists: Sequence[Optional[ScriptList]]) -> None:
    """Write a ``PlayerScriptsList`` chunk (used in both maps and ``.scb`` files)."""
    writer.begin_chunk("PlayerScriptsList", K_SCRIPTS_DATA_VERSION_1)
    for sl in script_lists:
        if sl is None:
            ScriptList().write(writer)
        else:
            sl.write(writer)
    writer.end_chunk()


def build_default_multiplayer_scripts() -> List[Script]:
    """Return the 3 default multiplayer victory/defeat scripts from GameLogic.cpp:1605-1663."""
    return [
        Script(
            name="MultiplayerPlayerDefeat",
            conditions=[[ScriptCondition(CondType.MULTIPLAYER_PLAYER_DEFEAT)]],
            actions=[ScriptAction(ActionType.LOCALDEFEAT)],
        ),
        Script(
            name="MultiplayerVictory",
            conditions=[[ScriptCondition(CondType.MULTIPLAYER_ALLIED_VICTORY)]],
            actions=[ScriptAction(ActionType.VICTORY)],
        ),
        Script(
            name="MultiplayerDefeat",
            conditions=[[ScriptCondition(CondType.MULTIPLAYER_ALLIED_DEFEAT)]],
            actions=[ScriptAction(ActionType.DEFEAT)],
        ),
    ]


def write_multiplayer_scripts_scb(path: Union[Path, str], scripts: Optional[Sequence[Script]] = None) -> bytes:
    """Write ``Data/Scripts/MultiplayerScripts.scb``."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    sl = ScriptList(scripts=list(scripts) if scripts is not None else build_default_multiplayer_scripts())
    writer = DataChunkWriter()
    write_player_scripts_chunk(writer, [sl])
    blob = writer.to_bytes()
    out_path.write_bytes(blob)
    return blob


def write_skirmish_scripts_scb(
    path: Union[Path, str],
    player_scripts_map: Mapping[str, ScriptList],
    teams: Sequence[Union[TeamDict, DictLike]] = (),
) -> bytes:
    """Write ``Data/Scripts/SkirmishScripts.scb``.

    Emits ``PlayerScriptsList``, ``ScriptsPlayers`` (v2), and ``ScriptTeams`` (v1),
    matching ``SidesList::readSkirmishScripts`` in ``SidesList.cpp:520-560``.
    """
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    writer = DataChunkWriter()
    names = list(player_scripts_map.keys())
    lists = [player_scripts_map[n] for n in names]

    # ScriptsPlayers v2 (no embedded side dicts: flag = 0)
    writer.begin_chunk("ScriptsPlayers", K_PLAYERS_NAMES_FOR_SCRIPTS_VERSION_2)
    writer.write_int(0)
    writer.write_int(len(names))
    for n in names:
        writer.write_ascii(n)
    writer.end_chunk()

    # ScriptTeams v1 (sequence of team Dicts)
    if teams:
        writer.begin_chunk("ScriptTeams", K_SCRIPT_TEAMS_VERSION_1)
        for t in teams:
            if isinstance(t, TeamDict):
                writer.write_dict(t.to_dict())
            else:
                writer.write_dict(t)
        writer.end_chunk()

    write_player_scripts_chunk(writer, lists)

    blob = writer.to_bytes()
    out_path.write_bytes(blob)
    return blob


def _parse_condition(reader: DataChunkReader, version: int) -> ScriptCondition:
    ctype = reader.read_int()
    iname = reader.read_name_key() if version >= K_SCRIPT_CONDITION_VERSION_4 else None
    nparms = reader.read_int()
    params = [ScriptParam.read(reader) for _ in range(nparms)]
    return ScriptCondition(condition_type=ctype, params=params, internal_name=iname)


def _parse_action(reader: DataChunkReader, version: int) -> ScriptAction:
    atype = reader.read_int()
    iname = reader.read_name_key() if version >= K_SCRIPT_ACTION_VERSION_2 else None
    nparms = reader.read_int()
    params = [ScriptParam.read(reader) for _ in range(nparms)]
    return ScriptAction(action_type=atype, params=params, internal_name=iname)


def _parse_script(reader: DataChunkReader, version: int) -> Script:
    name = reader.read_ascii()
    comment = reader.read_ascii()
    c_comment = reader.read_ascii()
    a_comment = reader.read_ascii()
    is_active = reader.read_bool()
    is_one_shot = reader.read_bool()
    easy = reader.read_bool()
    normal = reader.read_bool()
    hard = reader.read_bool()
    is_sub = reader.read_bool()
    delay = reader.read_int() if version >= K_SCRIPT_DATA_VERSION_2 else 0
    or_conds: List[List[ScriptCondition]] = []
    actions: List[ScriptAction] = []
    actions_false: List[ScriptAction] = []
    while not reader.at_end_of_chunk():
        label, ver, _ = reader.open_chunk()
        if label == "OrCondition":
            ands: List[ScriptCondition] = []
            while not reader.at_end_of_chunk():
                cl, cv, _ = reader.open_chunk()
                if cl == "Condition":
                    ands.append(_parse_condition(reader, cv))
                reader.close_chunk()
            or_conds.append(ands)
        elif label == "ScriptAction":
            actions.append(_parse_action(reader, ver))
        elif label == "ScriptActionFalse":
            actions_false.append(_parse_action(reader, ver))
        reader.close_chunk()
    return Script(
        name=name,
        conditions=or_conds,
        actions=actions,
        actions_false=actions_false,
        comment=comment,
        condition_comment=c_comment,
        action_comment=a_comment,
        is_active=is_active,
        is_one_shot=is_one_shot,
        easy=easy,
        normal=normal,
        hard=hard,
        is_subroutine=is_sub,
        delay_seconds=delay,
    )


def _parse_script_list(reader: DataChunkReader) -> ScriptList:
    sl = ScriptList()
    while not reader.at_end_of_chunk():
        label, ver, _ = reader.open_chunk()
        if label == "Script":
            sl.scripts.append(_parse_script(reader, ver))
        elif label == "ScriptGroup":
            gname = reader.read_ascii()
            gact = reader.read_bool()
            gsub = reader.read_bool() if ver >= K_SCRIPT_GROUP_DATA_VERSION_2 else False
            gscripts: List[Script] = []
            while not reader.at_end_of_chunk():
                slbl, sver, _ = reader.open_chunk()
                if slbl == "Script":
                    gscripts.append(_parse_script(reader, sver))
                reader.close_chunk()
            sl.groups.append(ScriptGroup(name=gname, scripts=gscripts, is_active=gact, is_subroutine=gsub))
        reader.close_chunk()
    return sl


def read_scb(path_or_bytes: Union[Path, str, bytes]) -> Dict[str, object]:
    """Parse an ``.scb`` file (or bytes) for unit testing and verification."""
    data = path_or_bytes if isinstance(path_or_bytes, (bytes, bytearray)) else Path(path_or_bytes).read_bytes()
    reader = DataChunkReader(data)
    result: Dict[str, object] = {"players": [], "teams": [], "script_lists": []}
    while not reader.eof():
        label, ver, _ = reader.open_chunk()
        if label == "ScriptsPlayers":
            read_dicts = reader.read_int() if ver >= K_PLAYERS_NAMES_FOR_SCRIPTS_VERSION_2 else 0
            count = reader.read_int()
            players = []
            for _ in range(count):
                pname = reader.read_ascii()
                if read_dicts:
                    reader.read_dict()
                players.append(pname)
            result["players"] = players
        elif label == "ScriptTeams":
            teams = []
            while not reader.at_end_of_chunk():
                teams.append(reader.read_dict_values())
            result["teams"] = teams
        elif label == "PlayerScriptsList":
            slists: List[ScriptList] = []
            while not reader.at_end_of_chunk():
                lbl2, _ver2, _ = reader.open_chunk()
                if lbl2 == "ScriptList":
                    slists.append(_parse_script_list(reader))
                reader.close_chunk()
            result["script_lists"] = slists
        reader.close_chunk()
    return result
