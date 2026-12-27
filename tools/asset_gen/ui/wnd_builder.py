"""Parser-exact SAGE .wnd UI layout builder for OpenCommand: Vanguard.

Enforces every rule from ``Core/GameEngine/Source/GameClient/GUI/GameWindowManagerScript.cpp``:
- Line 1: ``FILE_VERSION = 2;``
- ``STARTLAYOUTBLOCK ... ENDLAYOUTBLOCK`` with unquoted callback identifiers
- Inside every ``WINDOW``:
  1. ``WINDOWTYPE = ...;`` FIRST
  2. ``SCREENRECT = UPPERLEFT: x0 y0, BOTTOMRIGHT: x1 y1, CREATIONRESOLUTION: 800 600;`` SECOND
  3. ``NAME = "<basename>:<gadget_name>";`` (never includes ``Menus/`` prefix)
  4. Exact 9 entries per ``*DRAWDATA`` block
  5. Exact 6 color entries for ``TEXTCOLOR``
  6. ``CHILD ... ENDALLCHILDREN`` before ``END`` when a window has children

Visual theme: Dark Slate (``#121822E6``) & Amber-Gold (``#E5A93CFF``).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import List, Optional, Sequence, Tuple

RGBA = Tuple[int, int, int, int]

# Canonical OpenCommand: Vanguard Dark Slate & Amber-Gold Palette
THEME_BG: RGBA = (18, 24, 34, 230)         # #121822E6
THEME_BG_SOLID: RGBA = (14, 19, 28, 255)
THEME_BG_PANEL: RGBA = (22, 30, 44, 235)
THEME_BG_TRANS: RGBA = (0, 0, 0, 0)
THEME_BG_CTRL: RGBA = (26, 36, 52, 240)
THEME_BG_HILITE: RGBA = (46, 62, 88, 248)
THEME_BG_DISABLED: RGBA = (16, 20, 28, 180)
THEME_AMBER: RGBA = (229, 169, 60, 255)    # #E5A93CFF
THEME_AMBER_HI: RGBA = (255, 214, 118, 255)
THEME_AMBER_DIM: RGBA = (148, 108, 36, 220)
THEME_BORDER: RGBA = (68, 86, 112, 245)
THEME_TEXT: RGBA = (232, 238, 246, 255)
THEME_TEXT_DIM: RGBA = (130, 142, 160, 220)
THEME_TEXT_HI: RGBA = (255, 228, 148, 255)
THEME_SHADOW: RGBA = (0, 0, 0, 200)


def _fmt_rgba(c: RGBA) -> str:
    return f"{c[0]} {c[1]} {c[2]} {c[3]}"


def fmt_draw_data(
    color: RGBA = THEME_BG,
    border: RGBA = THEME_BORDER,
    image: str = "NoImage",
    count: int = 9,
) -> str:
    """Format an exact 9-entry ``*DRAWDATA`` value."""
    items = []
    for i in range(count):
        img = image if i == 0 else "NoImage"
        items.append(f"IMAGE: {img}, COLOR: {_fmt_rgba(color)}, BORDERCOLOR: {_fmt_rgba(border)}")
    return ", ".join(items)


def fmt_draw_data_entries(entries: Sequence[Tuple[RGBA, RGBA, str]], count: int = 9) -> str:
    """Format an exact 9-entry drawdata block from (color, border, image) entries."""
    items = []
    for i in range(count):
        color, border, image = entries[i] if i < len(entries) else entries[-1]
        items.append(f"IMAGE: {image}, COLOR: {_fmt_rgba(color)}, BORDERCOLOR: {_fmt_rgba(border)}")
    return ", ".join(items)


def fmt_text_color(
    en: RGBA = THEME_TEXT,
    dis: RGBA = THEME_TEXT_DIM,
    hi: RGBA = THEME_TEXT_HI,
    border: RGBA = THEME_SHADOW,
) -> str:
    return (
        f"ENABLED: {_fmt_rgba(en)}, ENABLEDBORDER: {_fmt_rgba(border)}, "
        f"DISABLED: {_fmt_rgba(dis)}, DISABLEDBORDER: {_fmt_rgba(border)}, "
        f"HILITE: {_fmt_rgba(hi)}, HILITEBORDER: {_fmt_rgba(border)}"
    )


@dataclass
class WndNode:
    wnd_file: str            # basename only, e.g. "MainMenu.wnd"
    name: str                # gadget name, e.g. "ButtonStart"
    wtype: str               # USER|PUSHBUTTON|STATICTEXT|...
    rect: Tuple[int, int, int, int]   # (x0, y0, x1, y1) at 800x600
    status: str = "ENABLED"
    style: Optional[str] = None
    text: Optional[str] = None
    tooltip_text: Optional[str] = None
    tooltip_delay: int = 500
    font_name: str = "Arial"
    font_size: int = 10
    font_bold: int = 0
    enabled_color: RGBA = THEME_BG
    enabled_border: RGBA = THEME_BORDER
    enabled_image: str = "NoImage"
    disabled_color: RGBA = THEME_BG_DISABLED
    disabled_border: RGBA = THEME_BORDER
    disabled_image: str = "NoImage"
    hilite_color: RGBA = THEME_BG_HILITE
    hilite_border: RGBA = THEME_AMBER
    hilite_image: str = "NoImage"
    enabled_drawdata: Optional[str] = None
    disabled_drawdata: Optional[str] = None
    hilite_drawdata: Optional[str] = None
    text_color: RGBA = THEME_TEXT
    text_disabled: RGBA = THEME_TEXT_DIM
    text_hilite: RGBA = THEME_TEXT_HI
    sys_cb: str = "[None]"
    inp_cb: str = "[None]"
    tip_cb: str = "GameWinDefaultTooltip"
    draw_cb: str = "[None]"
    extra_fields: List[str] = field(default_factory=list)
    children: List["WndNode"] = field(default_factory=list)
    create_w: int = 800
    create_h: int = 600

    def add(self, child: "WndNode") -> "WndNode":
        if child.wtype == "USER" and child.sys_cb == "[None]":
            if self.wnd_file == "MainMenu.wnd":
                child.sys_cb = "PassSelectedButtonsToParentSystem"
            else:
                child.sys_cb = "PassMessagesToParentSystem"
        self.children.append(child)
        return child

    def render(self, indent: int = 0) -> str:
        pad = "  " * indent
        x0, y0, x1, y1 = self.rect
        style_val = self.style or self.wtype
        # Ensure basename only (never "Menus/...")
        base = self.wnd_file.split("/")[-1]
        lines = [
            f"{pad}WINDOW",
            f"{pad}  WINDOWTYPE = {self.wtype};",
            f"{pad}  SCREENRECT = UPPERLEFT: {x0} {y0}, BOTTOMRIGHT: {x1} {y1}, CREATIONRESOLUTION: {self.create_w} {self.create_h};",
            f"{pad}  NAME = \"{base}:{self.name}\";",
            f"{pad}  STATUS = {self.status};",
            f"{pad}  STYLE = {style_val};",
            f"{pad}  SYSTEMCALLBACK = \"{self.sys_cb}\";",
            f"{pad}  INPUTCALLBACK = \"{self.inp_cb}\";",
            f"{pad}  TOOLTIPCALLBACK = \"{self.tip_cb}\";",
            f"{pad}  DRAWCALLBACK = \"{self.draw_cb}\";",
            f"{pad}  FONT = NAME: \"{self.font_name}\", SIZE: {self.font_size}, BOLD: {self.font_bold};",
        ]
        if self.text:
            lines.append(f"{pad}  TEXT = \"{self.text}\";")
        if self.tooltip_text is not None:
            lines.append(f"{pad}  TOOLTIPTEXT = \"{self.tooltip_text}\";")
            lines.append(f"{pad}  TOOLTIPDELAY = {self.tooltip_delay};")
        lines.append(f"{pad}  TEXTCOLOR = {fmt_text_color(self.text_color, self.text_disabled, self.text_hilite)};")
        for ef in self.extra_fields:
            lines.append(f"{pad}  {ef}")
        lines.append(f"{pad}  ENABLEDDRAWDATA = {self.enabled_drawdata or fmt_draw_data(self.enabled_color, self.enabled_border, self.enabled_image)};")
        lines.append(f"{pad}  DISABLEDDRAWDATA = {self.disabled_drawdata or fmt_draw_data(self.disabled_color, self.disabled_border, self.disabled_image)};")
        lines.append(f"{pad}  HILITEDRAWDATA = {self.hilite_drawdata or fmt_draw_data(self.hilite_color, self.hilite_border, self.hilite_image)};")

        if self.children:
            lines.append(f"{pad}  CHILD")
            for ch in self.children:
                lines.append(ch.render(indent + 2))
            lines.append(f"{pad}  ENDALLCHILDREN")
        lines.append(f"{pad}END")
        return "\n".join(lines)


class WndDocument:
    def __init__(
        self,
        wnd_file: str,
        init_cb: str = "[None]",
        update_cb: str = "[None]",
        shutdown_cb: str = "[None]",
    ) -> None:
        self.wnd_file = wnd_file.split("/")[-1]
        self.init_cb = init_cb
        self.update_cb = update_cb
        self.shutdown_cb = shutdown_cb
        self.roots: List[WndNode] = []

    def add_root(self, node: WndNode) -> WndNode:
        self.roots.append(node)
        return node

    def render(self) -> str:
        lines = [
            "FILE_VERSION = 2;",
            "STARTLAYOUTBLOCK",
            f"  LAYOUTINIT = {self.init_cb};",
            f"  LAYOUTUPDATE = {self.update_cb};",
            f"  LAYOUTSHUTDOWN = {self.shutdown_cb};",
            "ENDLAYOUTBLOCK",
        ]
        for r in self.roots:
            lines.append(r.render(0))
        return "\n".join(lines) + "\n"

    # ---- Convenience Gadget Factories ----

    def panel(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        *,
        status: str = "ENABLED",
        color: RGBA = THEME_BG,
        border: RGBA = THEME_BORDER,
        image: str = "NoImage",
        draw_cb: str = "W3DGameWinDefaultDraw",
        inp_cb: str = "[None]",
        sys_cb: str = "[None]",
        style: str = "USER",
    ) -> WndNode:
        if image != "NoImage" and "IMAGE" not in status:
            status = f"{status}+IMAGE"
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="USER", rect=rect,
            status=status, style=style,
            enabled_color=color, enabled_border=border, enabled_image=image,
            disabled_color=color, disabled_border=border, disabled_image=image,
            hilite_color=color, hilite_border=border, hilite_image=image,
            sys_cb=sys_cb, inp_cb=inp_cb, draw_cb=draw_cb,
        )

    def button(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        text: Optional[str] = None,
        *,
        tooltip: Optional[str] = None,
        image: str = "NoImage",
        hilite_image: str = "NoImage",
        color: RGBA = THEME_BG_CTRL,
        border: RGBA = THEME_AMBER_DIM,
        hilite_color: RGBA = THEME_BG_HILITE,
        hilite_border: RGBA = THEME_AMBER,
        status: str = "ENABLED",
        font_size: int = 10,
        font_bold: int = 1,
        draw_cb: str = "W3DGadgetPushButtonDraw",
    ) -> WndNode:
        if image != "NoImage" and "IMAGE" not in status:
            status = f"{status}+IMAGE"
        if image != "NoImage" and draw_cb == "W3DGadgetPushButtonDraw":
            draw_cb = "W3DGadgetPushButtonImageDraw"
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="PUSHBUTTON", rect=rect,
            status=status, style="PUSHBUTTON+MOUSETRACK", text=text, tooltip_text=tooltip,
            font_size=font_size, font_bold=font_bold,
            enabled_color=color, enabled_border=border, enabled_image=image,
            disabled_color=THEME_BG_DISABLED, disabled_border=THEME_BORDER, disabled_image=image,
            hilite_color=hilite_color, hilite_border=hilite_border, hilite_image=hilite_image,
            inp_cb="GadgetPushButtonInput", draw_cb=draw_cb,
        )

    def label(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        text: Optional[str] = None,
        *,
        centered: bool = False,
        font_size: int = 10,
        font_bold: int = 0,
        color: RGBA = THEME_BG_TRANS,
        border: RGBA = THEME_BG_TRANS,
        text_color: RGBA = THEME_TEXT,
        status: str = "ENABLED+NOINPUT",
    ) -> WndNode:
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="STATICTEXT", rect=rect,
            status=status, style="STATICTEXT", text=text,
            font_size=font_size, font_bold=font_bold,
            enabled_color=color, enabled_border=border,
            disabled_color=color, disabled_border=border,
            hilite_color=color, hilite_border=border,
            text_color=text_color, text_hilite=text_color,
            inp_cb="GadgetStaticTextInput", draw_cb="W3DGadgetStaticTextDraw",
            extra_fields=[f"STATICTEXTDATA = CENTERED: {1 if centered else 0};"],
        )

    def checkbox(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        text: Optional[str] = None,
        *,
        status: str = "ENABLED",
    ) -> WndNode:
        # Checkbox drawdata: [0]=background, [1]=unchecked box border/color, [2]=checked box color
        transparent = (0, 0, 0, 0)
        en = fmt_draw_data_entries([
            (THEME_BG_CTRL, THEME_BORDER, "NoImage"),
            (transparent, THEME_AMBER_DIM, "NoImage"),
            (THEME_AMBER_HI, THEME_AMBER_HI, "NoImage"),
        ])
        dis = fmt_draw_data_entries([
            (THEME_BG_DISABLED, THEME_BORDER, "NoImage"),
            (transparent, THEME_BORDER, "NoImage"),
            (THEME_TEXT_DIM, THEME_TEXT_DIM, "NoImage"),
        ])
        hi = fmt_draw_data_entries([
            (THEME_BG_HILITE, THEME_AMBER, "NoImage"),
            (transparent, THEME_AMBER, "NoImage"),
            (THEME_AMBER_HI, THEME_AMBER_HI, "NoImage"),
        ])
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="CHECKBOX", rect=rect,
            status=status, style="CHECKBOX+MOUSETRACK", text=text,
            enabled_color=THEME_BG_CTRL, enabled_border=THEME_BORDER,
            hilite_color=THEME_BG_HILITE, hilite_border=THEME_AMBER,
            enabled_drawdata=en, disabled_drawdata=dis, hilite_drawdata=hi,
            inp_cb="GadgetCheckBoxInput",
            draw_cb="W3DGadgetCheckBoxImageDraw" if "IMAGE" in status.upper() else "W3DGadgetCheckBoxDraw",
        )

    def radio(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        text: Optional[str] = None,
        group: int = 1,
        *,
        status: str = "ENABLED",
    ) -> WndNode:
        # Radio drawdata: [0]=background, [1]=unchecked box fill, [2]=checked box fill
        unchecked = (10, 14, 22, 255)
        checked = THEME_AMBER_HI
        en = fmt_draw_data_entries([
            (THEME_BG_CTRL, THEME_BORDER, "NoImage"),
            (unchecked, THEME_BORDER, "NoImage"),
            (checked, THEME_AMBER_HI, "NoImage"),
        ])
        dis = fmt_draw_data_entries([
            (THEME_BG_DISABLED, THEME_BORDER, "NoImage"),
            (unchecked, THEME_BORDER, "NoImage"),
            (THEME_TEXT_DIM, THEME_TEXT_DIM, "NoImage"),
        ])
        hi = fmt_draw_data_entries([
            (THEME_BG_HILITE, THEME_AMBER, "NoImage"),
            (unchecked, THEME_AMBER, "NoImage"),
            (checked, THEME_AMBER_HI, "NoImage"),
        ])
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="RADIOBUTTON", rect=rect,
            status=status, style="RADIOBUTTON+MOUSETRACK", text=text,
            enabled_color=THEME_BG_CTRL, enabled_border=THEME_BORDER,
            hilite_color=THEME_BG_HILITE, hilite_border=THEME_AMBER,
            enabled_drawdata=en, disabled_drawdata=dis, hilite_drawdata=hi,
            inp_cb="GadgetRadioButtonInput", draw_cb="W3DGadgetRadioButtonDraw",
            extra_fields=[f"RADIOBUTTONDATA = GROUP: {group};"],
        )

    def text_entry(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        *,
        maxlen: int = 64,
        secret: int = 0,
        numerical: int = 0,
        alphanum: int = 0,
        ascii_only: int = 1,
        status: str = "ENABLED",
    ) -> WndNode:
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="ENTRYFIELD", rect=rect,
            status=status, style="ENTRYFIELD+MOUSETRACK",
            enabled_color=(12, 16, 24, 245), enabled_border=THEME_BORDER,
            hilite_color=(18, 24, 36, 250), hilite_border=THEME_AMBER,
            inp_cb="GadgetTextEntryInput", draw_cb="W3DGadgetTextEntryDraw",
            extra_fields=[
                f"TEXTENTRYDATA = MAXLEN: {maxlen}, SECRETTEXT: {secret}, "
                f"NUMERICALONLY: {numerical}, ALPHANUMERICALONLY: {alphanum}, ASCIIONLY: {ascii_only};"
            ],
        )

    def slider(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        min_val: int = 0,
        max_val: int = 100,
        *,
        vertical: bool = False,
        status: str = "ENABLED",
    ) -> WndNode:
        wtype = "VERTSLIDER" if vertical else "HORZSLIDER"
        inp = "GadgetVerticalSliderInput" if vertical else "GadgetHorizontalSliderInput"
        drw = "W3DGadgetVerticalSliderDraw" if vertical else "W3DGadgetHorizontalSliderDraw"
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype=wtype, rect=rect,
            status=status, style=f"{wtype}+MOUSETRACK",
            enabled_color=(16, 22, 32, 240), enabled_border=THEME_BORDER,
            hilite_color=THEME_BG_HILITE, hilite_border=THEME_AMBER,
            inp_cb=inp, draw_cb=drw,
            extra_fields=[
                f"SLIDERDATA = MINVALUE: {min_val}, MAXVALUE: {max_val};",
                f"SLIDERTHUMBENABLEDDRAWDATA = {fmt_draw_data(THEME_AMBER, THEME_AMBER_HI)};",
                f"SLIDERTHUMBDISABLEDDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"SLIDERTHUMBHILITEDRAWDATA = {fmt_draw_data(THEME_AMBER_HI, THEME_AMBER)};",
            ],
        )

    def progress_bar(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        *,
        image: str = "NoImage",
        status: str = "ENABLED+NOINPUT",
    ) -> WndNode:
        if image != "NoImage" and "IMAGE" not in status:
            status = f"{status}+IMAGE"
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="PROGRESSBAR", rect=rect,
            status=status, style="PROGRESSBAR",
            enabled_color=(14, 20, 30, 240), enabled_border=THEME_AMBER_DIM,
            hilite_color=THEME_AMBER, hilite_border=THEME_AMBER_HI,
            hilite_image=image,
            draw_cb="W3DGadgetProgressBarDraw",
        )

    def listbox(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        *,
        length: int = 64,
        scrollbar: int = 1,
        autoscroll: int = 0,
        autopurge: int = 0,
        multiselect: int = 0,
        columns: Sequence[int] = (100,),
        status: str = "ENABLED",
    ) -> WndNode:
        col_str = f"COLUMNS: {len(columns)}"
        if len(columns) > 1:
            col_str += ", " + ", ".join(f"COLUMNS: {pct}" for pct in columns)
        lb_data = (
            f"LISTBOXDATA = LENGTH: {length}, AUTOSCROLL: {autoscroll}, SCROLLIFATEND: 0, "
            f"AUTOPURGE: {autopurge}, SCROLLBAR: {scrollbar}, MULTISELECT: {multiselect}, "
            f"{col_str}, FORCESELECT: 0;"
        )
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="SCROLLLISTBOX", rect=rect,
            status=status, style="SCROLLLISTBOX+MOUSETRACK",
            enabled_color=(12, 16, 24, 235), enabled_border=THEME_BORDER,
            hilite_color=(28, 38, 56, 245), hilite_border=THEME_AMBER,
            inp_cb="GadgetListBoxInput", draw_cb="W3DGadgetListBoxDraw",
            extra_fields=[
                lb_data,
                f"LISTBOXENABLEDUPBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_CTRL, THEME_BORDER)};",
                f"LISTBOXDISABLEDUPBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"LISTBOXHILITEUPBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_HILITE, THEME_AMBER)};",
                f"LISTBOXENABLEDDOWNBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_CTRL, THEME_BORDER)};",
                f"LISTBOXDISABLEDDOWNBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"LISTBOXHILITEDOWNBUTTONDRAWDATA = {fmt_draw_data(THEME_BG_HILITE, THEME_AMBER)};",
                f"LISTBOXENABLEDSLIDERDRAWDATA = {fmt_draw_data(THEME_AMBER_DIM, THEME_AMBER)};",
                f"LISTBOXDISABLEDSLIDERDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"LISTBOXHILITESLIDERDRAWDATA = {fmt_draw_data(THEME_AMBER, THEME_AMBER_HI)};",
            ],
        )

    def combobox(
        self,
        name: str,
        rect: Tuple[int, int, int, int],
        *,
        editable: int = 0,
        max_chars: int = 32,
        max_display: int = 8,
        status: str = "ENABLED",
    ) -> WndNode:
        return WndNode(
            wnd_file=self.wnd_file, name=name, wtype="COMBOBOX", rect=rect,
            status=status, style="COMBOBOX+MOUSETRACK",
            enabled_color=THEME_BG_CTRL, enabled_border=THEME_BORDER,
            hilite_color=THEME_BG_HILITE, hilite_border=THEME_AMBER,
            inp_cb="GadgetComboBoxInput", draw_cb="W3DGadgetComboBoxDraw",
            extra_fields=[
                f"COMBOBOXDATA = ISEDITABLE: {editable}, MAXCHARS: {max_chars}, MAXDISPLAY: {max_display}, ASCIIONLY: 1, LETTERSANDNUMBERS: 0;",
                f"COMBOBOXDROPDOWNBUTTONENABLEDDRAWDATA = {fmt_draw_data(THEME_AMBER_DIM, THEME_AMBER)};",
                f"COMBOBOXDROPDOWNBUTTONDISABLEDDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"COMBOBOXDROPDOWNBUTTONHILITEDRAWDATA = {fmt_draw_data(THEME_AMBER, THEME_AMBER_HI)};",
                f"COMBOBOXEDITBOXENABLEDDRAWDATA = {fmt_draw_data((12, 16, 24, 245), THEME_BORDER)};",
                f"COMBOBOXEDITBOXDISABLEDDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"COMBOBOXEDITBOXHILITEDRAWDATA = {fmt_draw_data((18, 24, 36, 250), THEME_AMBER)};",
                f"COMBOBOXLISTBOXENABLEDDRAWDATA = {fmt_draw_data((12, 16, 24, 248), THEME_BORDER)};",
                f"COMBOBOXLISTBOXDISABLEDDRAWDATA = {fmt_draw_data(THEME_BG_DISABLED, THEME_BORDER)};",
                f"COMBOBOXLISTBOXHILITEDRAWDATA = {fmt_draw_data(THEME_BG_HILITE, THEME_AMBER)};",
            ],
        )
