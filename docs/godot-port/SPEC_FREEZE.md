# LiberatedCommander — Phase 0 Frozen Gameplay Spec (`SPEC_FREEZE.md`)

> **Generated file — do not hand-edit.** Regenerate with `py -3 tools/asset_gen/spec_freeze.py`.
> `test_spec_freeze.py` verifies committed outputs match freshly generated spec data byte-for-byte and fail on cross-reference regressions.

## 1. Verification & Cross-Check Summary

All checks below are **asserted by `spec_freeze.py` on every run** (script fails loudly on any mismatch):

- **Objects:** 92 `Object` INI blocks parsed = **91 spawnable** (32 buildings + 39 units + 20 world objects) + 1 abstract `DefaultThingTemplate`.
- **Modules actually instantiated:** **24 distinct module classes** on spawnable objects (20 `Behavior` module types, 2 `Body` types (`ActiveBody` 42 total including default template, `StructureBody` 38), `W3DModelDraw` ×92, `BeaconClientUpdate` ×1). Complete 24-name set verified by parser, not by prior report.
- **Armor sets:** 10 sets covering 9 `DamageType` keys: `ARMOR_PIERCING`, `DEFAULT`, `EXPLOSION`, `FLAME`, `GATTLING`, `LASER`, `POISON`, `SMALL_ARMS`, `SNIPER`.
- **Weapons:** 35 weapons; `WeaponSpeed == 999999` iff `ProjectileObject` absent (`hitscan` true); `DelayBetweenShots` and `ClipReloadTime` converted with `ceil(ms*30/1000)` ticks; all have `RadiusDamageAffects = ALLIES ENEMIES NEUTRALS` (AoE damages allies and neutrals, not only enemies — see notes below).
- **Command data:** 123 `CommandButton`s, 40 `CommandSet`s using numeric slot keys `1`–`18` (`gen_ini_objects.py:745-746`, max 18 buttons/set — exact 6×3 HUD command card slots). Button keys are `TextLabel`, `DescriptLabel`, `ButtonImage`, `ButtonBorderType`, `Options`, and target keys `Object` / `Upgrade` / `Science` / `SpecialPower`; `Command` values are bare enum names (`DOZER_CONSTRUCT`, `UNIT_BUILD`, `PLAYER_UPGRADE`, `PURCHASE_SCIENCE`, `SPECIAL_POWER_FROM_SHORTCUT`, `ATTACK_MOVE`, `STOP`, `GUARD`, `SELL`, `EVACUATE`, `EXIT_CONTAINER`, `SET_RALLY_POINT`, `PLACE_BEACON`, etc.).
- **All 14 upgrades** have an upgrade button `CB_Upg_<name>` and are present in at least one `CommandSet` (none are UI-orphaned). `Upgrade_InfantryCaptureBuilding` is present on **all three factions' barracks**, confirming faction availability must be governed by CommandSet/purchasing structure rather than `UpgradeDef.side`.
- **All 9 grantable sciences** exist (`IsGrantable = Yes`, `SciencePurchasePointCost = 1`), of which 8 map 1:1 to an active `SpecialPower` via `RequiredScience` and the 9th is `SCIENCE_INS_BOUNTY` (Cash Bounty — see locked passive wiring below).
- **Map byte round-trip:** all 9 maps were freshly generated into a temporary directory by `gen_maps.generate_all()` and parsed back with our `map_reader` (`DataChunkReader`); CRCs, waypoint link endpoints, height/tile array sizes, and object counts all verified.
- **Spec open confirmations remaining:** **0** (must reach 0 before Phase 0 exit sign-off).

## 2. Core Timing, Conversion & Multiplayer Constants

- Logic tick rate: **30 Hz** (`LOGICFRAMES_PER_SECOND = 30`).
- `parseDurationUnsignedInt(ms)` = **`ceil(ms * 30 / 1000)`** integer ticks (C++ `INI.cpp:1818-1823`): `400 ms` → **12 ticks**, `2000 ms` → **60 ticks**, `1 ms` → **1 tick**.
- `parseDurationReal(ms)` = exact `ms * 30 / 1000` Real frames (no ceil): `5000 ms` → `150.0` frames.
- Multiplayer starting money choices: **[5000, 10000, 20000, 50000]** — default (unique `Default = Yes`) = **$10000**.
- Multiplayer settings: `StartCountdownTimer = 5` s, `MaxBeaconsPerPlayer = 3`, `UseShroud = Yes`, random template/start/color enabled.
- Ranks (`Rank.ini`): `Rank 1: XP>=0, +1 pt | Rank 2: XP>=800, +1 pt | Rank 3: XP>=2000, +2 pt | Rank 4: XP>=3600, +2 pt | Rank 5: XP>=5600, +3 pt`.
- **Ranks/science notes:** total science purchase points across ranks 1–5 = `1+1+2+2+3 = 9`, while each faction only lists 3 faction sciences of cost 1 (`PurchaseScienceCommandSetRank1/3/8` in `PlayerTemplate`). Initial rank-1 science point grant at match start and exact rank-to-command-set thresholds are resolved from C++ rank report below.

## 3. Economy (Verified Constants + Legacy Bugs Fixed in Port)

- **Supply box value:** **$100** per box (`ValuePerSupplyBox` omitted from GameData.ini → C++ default 100).
- **`SupplyDock`:** `StartingBoxes = 200` (**$20000** per dock), boxes **deplete permanently** (no respawn), `DeleteWhenEmpty` defaults FALSE so empty dock building **persists** at 0 boxes.
- **Harvest load/unload cycle (exact C++ rules):**
  - Load: **1 box per 12 ticks** (`SupplyWarehouseActionDelay = 400 ms` → 12 ticks) until harvester carries `MaxBoxes` or dock empties. Each `action()` decrements dock stock by 1.
  - Unload: a single supply-center `action()` unloads **all carried boxes** after `SupplyCenterActionDelay` (12 ticks) and credits **`boxes_delivered × $100`**. Partial loads pay per box actually carried.
  - `MaxBoxes` values: `CoalitionSupplyVTOL` = **6** ($600 max trip), `SyndicateSupplyTruck` = **3** ($300 max trip), port-fixed `InsurgentWorker` = **2** ($200 base trip before Field Boots).
  - `NumberApproachPositions = -1` = dynamic/unbounded approach slots (initial capacity 10, grows on demand, always clear to approach).
  - `SupplyWarehouseScanDistance = 700` world units (legacy C++ multiplied by 2 for AI controllers to 1400; our port uses **uniform 700** for all controllers to avoid hidden scan-range asymmetry unless explicitly set by difficulty handicap).

**Legacy bugs confirmed by code audit and how our port fixes them (`completeness_decision`):**

1. **Neutral supply economy was non-functional in legacy build:** `SupplyDock` lacks `SupplyWarehouseCreate` module, and only that module calls `ResourceGatheringManager.addSupplyWarehouse` → legacy harvesters' warehouse search list was **empty**. **Port fix:** every spawned `SupplySource` dock registers itself as harvestable in `lc-sim` world state directly on map load/spawn and unregisters on removal; AI and player auto-seek scan `SupplySource` components via partition grid. Also export `SUPPLY_SOURCE` in `kind_of` flags for docks.
2. **`InsurgentWorker` could not harvest at all:** `kind == 'dozer'` branch gave it only `DozerAIUpdate`. **Port fix:** separate `Builder` and `Harvester` capability components; `InsurgentWorker` has both (`harvest_boxes = 2`), explicit build/harvest orders prioritized, idle auto-harvest when no build tasks pending. Field Boots (+25% speed, +1 box to 3 = +50% trip capacity) works on a real loop.
3. **`SupplyCenterCreate` spawns NO free harvester:** verified `SupplyCenterCreate.cpp` has no module-data fields, empty `onCreate()`, and `onBuildComplete()` only registers the supply center. **Resolution to earlier open question: ZERO free initial harvesters spawned by `SupplyCenterCreate`.** Starting worker/dozer + starting cash trains the first harvester from the supply depot. Update depot/refinery/stash tooltip strings so they do not falsely claim free unit spawns (`InsurgentSupplyStash` desc `'spawns a Worker'` → clarify it trains Workers which gather and build).

### Passive income (`AutoDepositUpdate`) and `TechOilDerrick`

| Source | `DepositAmount` per payout | Period | Notes |
|---|---:|---|---|
| `CoalitionSupplyDrop` | $240 | 60 ticks (2.0 s) | Player-owned once constructed; starts paying 60 ticks after completion |
| `SyndicateSignalCenter` | $200 | 60 ticks (2.0 s) | Player-owned once constructed; starts paying 60 ticks after completion |
| `InsurgentBlackMarket` | $200 | 60 ticks (2.0 s) | Player-owned once constructed; starts paying 60 ticks after completion |
| `TechOilDerrick` | $20 | 60 ticks (2.0 s) | Civilian (pays 0 until captured) |

- Pays **only** when construction complete (`constructionPercent == -1`) and owner is **not neutral**. Reschedules timer continuously every 60 ticks even while under construction.
- `Upgrade_AmericaSupplyLines` (+10%) uses the C++ `UpgradedBoost` concept on `AutoDeposit` for Coalition's payouts: `CoalitionSupplyDrop` **$240 → $264** per 60 ticks (exact integer `240 * 11 // 10`). Harvester box deliveries do not receive this boost (matching C++ `SupplyTruckAIUpdate::getUpgradedSupplyBoost() == 0` and PLAN.md §4.2).

## 4. Power Grid & Low-Energy Rules (Verified)

- `BuildingDef.power` emits as **`EnergyProduction`** (positive = production, negative = consumption). Only `CoalitionFusionGen` (**+6**) and `SyndicateReactorCore` (**+10**) produce power. All 10 Insurgent buildings have `power = 0`. `BuildingDef.energy_prod` and `FACTIONS[*]['uses_power']` are **not emitted to INI** by legacy generator (port explicitly exports `uses_power` in `factions.data`).
- Under-construction buildings contribute **no** power production/consumption until construction completes. Disabled positive producers stop contributing production (consumers still consume).
- Brownout condition: `production < consumption` (or power sabotage). **Verified brownout effects in current data:**
  1. **Disables radar** (`disableRadar()`), regardless of radar upgrade (unless disable-proof radar count > 0, which no INI sets). Radar returns when power restored.
  2. Disables `KINDOF_POWERED` objects — **zero generated objects have `POWERED` KindOf**, so **turrets do NOT shut off during brownout** in current data. Port keeps this exact behavior and states HUD tooltip truthfully: *'Low power disables radar and slows production and construction.'*
- **Build time penalty formula (`ThingTemplate::calcTimeToBuild`):** `base_ticks = BuildTime * 30`, multiplied by handicap and `(1 + productionTimeChangePercent)`, then divided by `penaltyRate`, and multiplied by `MultipleFactory = 0.85` per **extra** completed matching production facility beyond the first (`0.85^(n-1)`).
  - With `Min=0.5, Max=0.8, Modifier=1.0`: when `E < 1.0`, `penaltyRate = min(0.8, max(0.5, E))` (so 0.8..1.0 energy ratio runs at 0.8× speed = 1.25× time; ≤0.5 ratio runs at 0.5× speed = 2× time). At `E >= 1.0`, speed is 1.0×.
- **Zero-consumption legacy quirk fixed:** C++ `getEnergySupplyRatio()` returns raw `production` when `consumption == 0` → `0.0` for Insurgents and pre-powerplant Coalition/Syndicate, causing an unintended **2× build-time penalty** even at 0 brownout. **Port rule:** when `consumption == 0` OR faction `uses_power == false`, energy supply ratio is defined as `1.0` and brownout is `false`.

## 5. Production Payment, Refunds, and Selling (Dead INI Keys Identified)

- **Upfront payment:** full cost withdrawn when queued (`ProductionUpdate.cpp:398-401` for units, `:302-304` for upgrades); progress counts ticks against `calcTimeToBuild`. Max queue length **9**.
- **Cancel refunds are 100%, not 50%:** `RefundPercent = 50.0%` in `GameData.ini` is a **dead key** (`m_RefundPercent` has no reader in engine code!). Canceling queued units or upgrades refunds **100%** of `calcCostToBuild`; canceling an under-construction building refunds **100%** and destroys it; destroying a production building refunds 100% of all queued items. `BuildSpeed = 1.0` is also a **dead key** (no reader).
- **Selling structures:** `SellPercentage` (default **1.0 = 100%**, not `SellPercent`) of `calcCostToBuild` (not health-scaled). At sell start: immediately refunds/clears production queue, marks `OBJECT_STATUS_SOLD` + unselectable, freezes production, starts ~180-tick (6.0 s) dismantle animation (45-tick scaffold delay then percent reduction to −50%). Refund and destroy land at exact **`sell_start_tick + 180`** in port (deterministic integer schedule).

## 6. Construction & Placement Rules (No Base Build Radius!)

- **Construction model:** building spawns **immediately** at placement with `OBJECT_STATUS_UNDER_CONSTRUCTION`, `construction_percent = 0.0`, and **exactly 1.0 absolute HP** (overriding `MaxHealth`/`InitialHealth` — `DozerAIUpdate.cpp:1745-1747`). Full cost deducted at placement.
- **Per working tick while builder docked:** `construction_percent += 100 / frames_to_build` and `hp += max_hp / frames_to_build` (both linear over `frames_to_build`). Completion at `>= 100%` clears under-construction status, adjusts player power grid, and runs build-complete hooks (supply center registration, radar, superweapon power timers).
- **Build-radius assumption corrected:** `MaxBuildingPlacementDistance` **does not exist** in this engine or INIs (`GlobalData.cpp:382-399` has no such field). Placement is **not** restricted to a radius around your base; it is limited by:
  1. Inside playable map extent (`MapObject` pathfind extent);
  2. **Clear shroud** (`CELLSHROUD_CLEAR`) for human builder;
  3. **Flatness:** max minus min terrain height over footprint (sampled every 10 units) `<= AllowedHeightVariationForBuilding` = **20.0** (no slope-angle test);
  4. **Terrain:** ground layer, non-water/non-cliff/non-impassable/non-`RestrictConstruction` tiles (all 6 `Terrain.ini` types set `RestrictConstruction = No`);
  5. **Map-edge margin:** `MinDistFromEdgeOfMapForBuild = 30.0` world units from map extent edges;
  6. **Overlap & exit clearance:** blocks immobile structures (including factory exit rectangles), enemies, disabled objects, busy-ability allies. **Idle allied mobile units do NOT block placement** — they receive move-away orders to `0.5..1.5 × (1.4 × sqrt(major² + minor²))` distance via `LogicRng` (deterministic & hashed); enemies/immobiles present cancel human placement. Decorative removable trees/props in footprint are cleared.
  7. **Dozer reachability & approach:** human builder requires quick-path availability to site (`CLEAR_PATH`) and dozer approaches within `maxRadius = 100` of site to build (`maxZDelta = 10`). `SupplyBuildBorder = 20` is **inactive** because no generated building has `CANNOT_BUILD_NEAR_SUPPLIES`.
  - Legacy AI skipped placement validation (`'The ai will validate, or cheat'`). **Port rule:** AI uses the same placement validator with deterministic search (no AI structure overlap cheats).

## 7. Dozer Repair, Physics Defaults, and `Armor.ini` Facts

- **Dozer repair:** manual/context repair heals `max_hp * 0.02 / 30` HP per tick (**2% max HP/s**) on non-enemy structures (`canRepairObject` rules: structure, non-enemy, not dead/under-construction, damaged). **Only one repair benefactor at a time** per structure (benefactor lock expiry = now + 2 ticks — second dozer does not stack healing).
- **Bored auto-repair:** after **>150 ticks** (`5000 ms` → `150` Real frames) idle with no tasks, dozer searches closest same-player repairable structure within **150** units (human) / **225** units (computer × `AIDozerBoredRadiusModifier` = 1.5). Applies to `InsurgentWorker` too via Builder capability.
- **Physics defaults (knockback only, custom deterministic integration):** gravity `-1.0` world units/**frame²** (`Gravity` not emitted → default `m_gravity = -1.0`; `parseAccelerationReal` divides by 900 when INI-set). Masses: infantry/hero & InsurgentWorker `10`, `kind == 'aircraft'` `80`, other vehicles/dozers/heli/VTOL `50`, debris `50`; buildings have no `PhysicsBehavior` (immobile). Default per-frame frictions Forward `0.15`, Lateral `0.15`, Z `0.8`, Aero `0.0`, `ShockResistance = 0`, `AllowBouncing = False`.
- **`Armor.ini` damage types:** `POISON` on infantry armor is `130%` (`ArmorInfantry`) while most vehicles/structures/dozers are `0%` poison; `ArmorInfantry` has `LASER = 0%` (infantry are immune to `LASER` in current armor table — `Laser` weapon deals 0 to infantry armor! Recorded as real table value; balance data preserved unless human chooses otherwise). `ArmorDefault` lists only `DEFAULT = 100%` (omitted-key fallback rule tracked in confirmations if not already resolved).
- **Weapon anti-air fields:** emitted as `AntiAirborneVehicle = Yes` and `AntiAirborneInfantry = Yes` (10 weapons, all of which also have `AntiGround = Yes`). Min-range weapons: `Wep_CoalitionTomahawk` (90), `Wep_SyndicateArtillery` (85), `Wep_InsurgentBuggyRocket` (60), `Wep_InsurgentScud` (95).

## 8. Object Creation Lists (`ObjectCreationList.ini`)

| OCL | Kind | Payload | Count / Spread |
|---|---|---|---|
| `OCL_GenericDebris` | `CreateDebris` | Model `prop_debris`, Mass `25.0`, Disposition `LIKE_EXISTING RANDOM_FORCE` | Count=3 |
| `OCL_ParadropCoalition` | `CreateObject` | CoalitionAssaultTrooper | Count=4 SpreadFormation=Yes MinDistA=12.0 MinDistB=12.0 |
| `OCL_AmbushInsurgents` | `CreateObject` | InsurgentMilitia | Count=5 SpreadFormation=Yes MinDistA=10.0 MinDistB=10.0 |
| `OCL_OrbitalStrike` | `CreateObject` | Proj_Bomb | Count=1 SpreadFormation=No MinDistA=- MinDistB=- |

## 9. Maps Summary (Parsed Back from Serialized `.map` Files)

- Global map constants: `MAP_XY_FACTOR = 10.0`, `MAP_HEIGHT_SCALE = 0.625` (`MAP_XY_FACTOR / 16`), `BORDER = 10` cells.
- **Bridges placed on any map:** `False`; **nonzero blend indices (blend tiles):** `False`; **nonzero extra blend indices:** `False`.

| Map | Playable cells | Players | MP | Weather | Objects | Waypoints (links) | Water polygons | Perimeter triggers | Terrain classes |
|---|---|---:|---|---|---:|---:|---|---|---|
| `Dustbowl_Valley` | 160×160 | 2 | True | NORMAL | 36 | 27 (18) | — | 4 | DesertSand_01, DesertRock_01, Dirt_01 |
| `Emerald_Crossing` | 160×160 | 2 | True | NORMAL | 46 | 27 (18) | WaterArea_River | 4 | Grass_01, Dirt_01, DesertRock_01 |
| `Frostline_Ridge` | 200×200 | 4 | True | SNOW | 60 | 53 (36) | — | 8 | Snow_01, DesertRock_01, Dirt_01 |
| `Iron_Metropolis` | 200×200 | 4 | True | NORMAL | 32 | 53 (36) | — | 8 | UrbanAsphalt_01, Dirt_01, Grass_01 |
| `Six_Peaks_Basin` | 240×240 | 6 | True | NORMAL | 42 | 79 (54) | — | 12 | DesertSand_01, DesertRock_01, Dirt_01 |
| `ShellMapLiberatedCommander` | 120×120 | 2 | False | NORMAL | 57 | 27 (18) | — | 4 | DesertSand_01, DesertRock_01, UrbanAsphalt_01 |
| `Campaign_USA` | 160×160 | 2 | False | NORMAL | 40 | 27 (18) | — | 4 | DesertSand_01, DesertRock_01, Dirt_01 |
| `Campaign_China` | 160×160 | 2 | False | NORMAL | 50 | 27 (18) | WaterArea_River | 4 | Grass_01, Dirt_01, DesertRock_01 |
| `Campaign_GLA` | 240×240 | 2 | False | NORMAL | 46 | 79 (54) | — | 12 | DesertSand_01, DesertRock_01, Dirt_01 |

## 10. Capture Button Audit

- `CommandButton`s with `Command = CAPTURE_BUILDING` (or containing `CAPTURE`): `[]` (empty means legacy emits NO capture button — Phase 1 exporter adds explicit Capture command button).
- `CS_UnitCapture` slots currently: `['Command_AttackMove', 'Command_Guard', 'Command_Stop']`.

## 11. Capture Mechanics (Verified Legacy = Inert; Port Wiring Locked)

- **Legacy GUI command name `CAPTURE_BUILDING` does NOT exist** in `TheGuiCommandNames` (`ControlBar.h:167-276`). Legacy capture is a **SpecialPower** (`SPECIAL_INFANTRY_CAPTURE_BUILDING`) run by `SpecialAbilityUpdate`, and context capture only looks for a button with `Command = SPECIAL_POWER` (not `SPECIAL_POWER_FROM_SHORTCUT`).
- **Legacy data has zero capture wiring:** `UnitDef.can_capture` is never read by `gen_ini_objects.py` (pure Python field); there is no `CAPTURER` KindOf in the engine; no capture `SpecialPower` template, `SpecialAbilityUpdate`, or button exists; C++ never checks `Upgrade_InfantryCaptureBuilding`. Capture is 100% inert in legacy.
- **Capture-capable units (`roster.UnitDef.can_capture = True`):** `CoalitionAssaultTrooper`, `SyndicateShockTrooper`, `SyndicateCyberOp`, `InsurgentMilitia`. `KindOf = CAPTURABLE` is emitted on HQ buildings and world tech structures (`TechOilDerrick`, `TechHospital`, `TechArtilleryPlatform`); enemy buildings are capturable regardless of `CAPTURABLE`.
- **Target eligibility (C++ `ActionManager::canCaptureBuilding`):** target must be `STRUCTURE`, alive/not effectively dead, not under construction, not `SOLD`, not `IMMUNE_TO_CAPTURE`, not shrouded to capturer; relationship **`ENEMIES` always allowed** (even without `CAPTURABLE`), non-enemy requires `CAPTURABLE` and `!= ALLIES` (allies can never be captured); garrison occupant count must be **0**.
- **Interrupts (C++ `SpecialAbilityUpdate`):** channel aborts on capturer moving, non-AI order during prep, capturer death, target death, or target becoming same team / allied. **Taking damage alone does NOT abort capture.** First capturer to finish transfers ownership and other capturers abort (same team).
- **Port-defined numeric constants (no legacy capture INI existed):** channel = **450 ticks** (15.0 s at 30 Hz), range = ground center-to-center distance ≤ target geometry radius + **30.0** world units, face target required. Gate = unit `can_capture == true` **AND** owning player has **`Upgrade_InfantryCaptureBuilding`** (Capture Protocols).
- **Port completion & UI rules:** on completion transfer structure ownership (works on garrisonable bunkers too — C++'s clear-only quirk is not used because garrison must be empty before channeling), cancel & 100%-refund queued production **to previous owner**, reset AutoDeposit timer to `now + 60 ticks` (capture bonus = 0), preserve current HP, emit `StructureCaptured` + EVA `BuildingStolen` to victim. Capture command button and EMP Mines command button are **Godot-export-only** (`command_overlay.py`) so legacy C++ `CommandButton.ini` never sees unknown `Command=` strings.
- **Godot command overlay verified:** 123 legacy buttons → **125** exported buttons; 40 → **41** sets; overrides `{'SyndicateCyberOp': 'CS_UnitBasic_Capture'}` (gives `SyndicateCyberOp` Capture button without showing Capture on non-capturers using `CS_UnitBasic`). `Deploy EMP Mines` added to `CS_SyndicateHQ` and `CS_SyndicateTech` in exported Godot sets.

## 12. Combat: Range, Armor, Splash, Slots, Projectiles & Physics

- **Armor multipliers:** `DEFAULT` maps to all 9 damage types first (`Armor.cpp:83-101`), specific types override → `armors_resolved_with_default_fallback` exported in spec JSON (`ArmorDefault` = 100% for all types). Armor multiplies damage directly (`Armor.cpp:67-80`).
- **Splash damage has NO linear taper:** C++ formula `(distSq <= primaryRadiusSq) ? primaryDamage : secondaryDamage` (`Weapon.cpp:1551`) with `SecondaryDamage = 0` omitted → **full `PrimaryDamage` inside `PrimaryDamageRadius` and 0 outside**. `PrimaryDamageRadius == 0` hits only the direct target. Splash uses **3D bounding sphere distance** (`FROM_BOUNDINGSPHERE_3D`) and `RadiusDamageAffects` (`ALLIES ENEMIES NEUTRALS`) filters non-primary victims — **splash hits allies and neutrals but skips the shooter's self entity**. `DeathType` is `NORMAL` on all 35 weapons.
- **Range formula (verified active GeneralsMD flags):** `maxR_eff = max(0, AttackRange - 2.5)`, `minR_eff = max(0, MinimumAttackRange - 2.5)`; range checks use **2D edge-to-edge distance** (`edge2d = max(0, center_dist_2d - rA - rB)` for object targets, `max(0, center_dist_2d - rA)` for position targets): in range iff `minR_eff <= edge2d <= maxR_eff` (`min` `<` rejects, `max` `<=` accepts). Projectile vs non-projectile decided by `ProjectileObject` presence (`hitscan` flag); non-projectile damage delay = `dist / speed_per_tick` (`< 1` tick → immediate; all our hitscan `WeaponSpeed = 999999` are immediate).
- **Velocity conversion:** `parseVelocityReal` divides by **30** (`WeaponSpeed = 420` → **14 units/tick**). `Weapon` defaults `reloadType = AUTO_RELOAD` (all clips auto-reload in place). All 38 `WeaponSet`s use **`PRIMARY`** only (32 armed units + 6 armed buildings). 23 turreted objects use `TURRET`/`PITCH`/`MUZZLEFX01` (`TurretTurnRate = 180`, `TurretPitchRate = 90` deg/s); 4 jets/heli have `MUZZLEFX01` launch bone only; infantry map anims `IDLA`/`WLKA`/`FIRA`/`DIEA` via conditions `None`/`MOVING`/`FIRING_A`/`DYING` (exact `draw_subblocks` exported in spec JSON). `barrel_count` computed by exporter from W3D `MUZZLEFX*` pivot count (never INI).
- **Projectiles (`DumbProjectileBehavior`):** defaults `MaxLifespan = 300` ticks, `DetonateCallsKill = false`, `FirstHeight = SecondHeight = 12` (generator sets 12), detonation damage comes from **firing weapon's own `WeaponTemplate`** at impact point. Port trajectory uses clean deterministic parabolic track (avoiding C++ `PercentIndent = 0` vertical-hump quirk): ground `lerp` from launch point to fixed target ground point captured at fire, `z(t)` parabola `4*t*(1-t)*arc_peak` with `arc_peak = max(12, dist*0.15)`, `flight_ticks = max(1, ceil(horiz_dist / speed_per_tick))`, impact on exact tick `launch_tick + flight_ticks`.
- **Fixed-point numeric guard:** squared world distances like `1600² = 2,560,000` **overflow Q16.16 `i32` (`Fixed` max 32,767)** — squared distance comparisons must use `i64` raw-Q16.16 squared integers or `isqrt` on `u64` (never `Fixed` squares). Recorded in PORTING.md §2 rule 3.
- **Damage-state thresholds:** `UnitDamagedThreshold = 0.5`, `UnitReallyDamagedThreshold = 0.1` → states `BODY_PRISTINE` (>50% HP), `BODY_DAMAGED` (>10%..50%), **`BODY_REALLYDAMAGED` (0 < HP% ≤ 10%)**, `BODY_RUBBLE` (0).
- **Inert trap & tech notes:** `InsurgentDemoTrap` has weapon `Wep_InsurgentTrap` but no AI/trap module in legacy → port implements `DemoTrap` proximity behavior (`PORT_DEFINED['insurgent_demo_trap_fix']`). `TechArtilleryPlatform` has no weapon (tooltip corrected in `truthful_desc_overrides`).

## 13. Containment & Healing (Garrison, Transport, AutoHeal Legacy Inertness)

- **Garrison (7):** `CoalitionFireBase`, `SyndicateConcreteBunker`, `InsurgentWarPalace`, `InsurgentTunnelNetwork` (`ContainMax = 5`) and `CivilianBuilding01/02/03` (`ContainMax = 6`). `AllowInsideKindOf` defaults to `INFANTRY`. **Garrison occupants fire their OWN weapons** from garrison positions (`GarrisonContain::isPassengerAllowedToFire` true, 0 garrison weapon bonus since no `WeaponBonus` blocks); a bunker/palace's own separate weapon (Fire Base `Wep_CoalitionFB`, Tunnel Network `Wep_InsurgentMG`) also fires via its own turret.
- **Garrison ejection:** once building HP ratio drops to **≤ 10%** (`BODY_REALLYDAMAGED` and no `GARRISONABLE_UNTIL_DESTROYED` KindOf — none of our buildings have it), all occupants are ejected and **no new occupants may enter** until healed above 10%. On container death occupants are ejected alive (if garrison still occupied).
- **Transport (3):** `CoalitionReconBuggy` (`Slots = 5`), `SyndicateTroopCrawler` (`Slots = 8`), `InsurgentTechnical` (`Slots = 5`), `AllowInsideKindOf = INFANTRY`, `HealthRegen%PerSec = 5` → occupants heal **5% max HP/sec** (`max_hp * 5 / 100 / 30` per tick). **`PassengersAllowedToFire` omitted (default false) → transport passengers CANNOT shoot.** On death, occupants over passable ground spill out alive at container position; occupants whose locomotor cannot path at container terrain (over water/cliff) die.
- **AutoHealBehavior was inert in legacy:** `StartsActive` omitted → C++ default `m_initiallyActive = false` → **both `CoalitionAmbulance` and `TechHospital` slept forever**. **Port fix:** heal auras active by default with exact INI values: `CoalitionAmbulance` heals **10 HP every 30 ticks** (1 s) within **110** radius; `TechHospital` heals **15 HP every 30 ticks** within **150** radius. Target filter per C++ active defaults (`ALLOW_ALLIES` relationship — owner and allied teammates; all KindOf including self since `SkipSelfForHealing` false; HP < max; single-benefactor lock). Tooltips updated to match.

## 14. Special Powers, Cooldowns & Targeting

- **All 11 are inert/no-op in legacy:** 3 superweapons have only `OCLSpecialPower` (`OCL_OrbitalStrike`, default `CREATE_AT_EDGE_NEAR_SOURCE`) → spawn 1 `Proj_Bomb` at nearest map edge that detonates with no damage; 8 general powers have **zero `SpecialPowerModule` on any object**. C++ `SpecialPower.cpp` itself contains no per-enum dispatch — execution belongs to modules.
- **`ReloadTime` ticks (ceil ms→ticks):** superweapons Orbital Beam **7200t** (240 s), Ballistic Strike **9000t** (300 s), Rocket Barrage **8100t** (270 s); general powers Airstrike & Artillery **5400t**, Paradrop/Mines/Ambush **4500t**, EMP **6300t**, Recon **1800t** (60 s), Repair **3600t** (120 s).
- **Cooldown policy (verified C++ for science purchase; explicit fix for legacy superweapon missing module):**
  - Cooldowns tracked per player per `power_id` (in `World` player state, hashed & snapshotted).
  - **General powers:** unlocked by owning `RequiredScience`; on purchase cooldown = **0 (ready immediately**, matching `Player::addScience` → `setReadyFrame(now)`); after firing reset to `reload_ticks` and tick down every tick.
  - **Superweapons:** unlocked while owning ≥1 **completed** provider (`SP_OrbitalBeam` ← `CoalitionOrbitalBeam`, `SP_BallisticMissile` ← `SyndicateBallisticSilo`, `SP_RocketBarrage` ← **`InsurgentRocketSilo`** — exact INI name). **Port fix:** first provider completion starts full charge at `reload_ticks` (rejects legacy accidental instant-ready-on-build caused by missing `SpecialPowerCreate`); cooldown ticks only while ≥1 completed provider alive (pauses when all lost, resumes on rebuild — no rebuild reset exploit); firing resets to `reload_ticks`. Public timer (`public_timer = Yes`) broadcast to all players and drives EVA threshold warnings.
- **Targeting (verified `ActionManager`):** all 11 are **location-only** (no unit target / no untargeted cast). 10 require non-shroud (visible) target; **`SPECIAL_SPY_SATELLITE` (Recon) can target anywhere on map including shroud**. Paradrop rejects underwater target points.
- **Limit Superweapons match option:** legacy `LimitSuperweapons` checkbox did nothing because `MaxSimultaneousOfType` defaults to `0` (unlimited) and never uses `DeterminedBySuperweaponRestriction` in generated INIs. Port wires it to cap each player to **1** superweapon structure when checked.

### Curated Power Handler Parameters (`port_defined` values for all 11 `powers.data` handlers)

Every effect footprint is machine-verified by `validate_power_params` to fit within the power's `RadiusCursorRadius`, so HUD cursor circles match real effect zones.

| Power | `handler` | Reach / cursor radius & key effect parameters (all read from `powers.data`) | Init sound | Cooldown (t) |
|---|---|---|---|---:|
| `SP_OrbitalBeam` | `orbital_beam` | reach 50+28 vs cursor 100; 15t pulse interval, 300t duration after 45t warmup, 180 dmg (DEFAULT) | `sfx_beam_hum` | 7200 |
| `SP_BallisticMissile` | `missile_strike` | 3 blast rings outer radii ['150', '110', '70'] vs cursor 150; max dmg [2500, 800, 300], linear inner→outer falloff, launch+flight 180t | `sfx_expl_nuke` | 9000 |
| `SP_RocketBarrage` | `rocket_salvo` | spread 90+splash 48 ≤ cursor 150; 16 rockets, dmg 300; poison hazard 18 dmg every 15t for 150t | `sfx_scud_launch` | 8100 |
| `SP_CoalitionAirstrike` | `airstrike` | 2 parallel strikes, 5 bombs each along ±42, splash 30, dmg 160 (extent within cursor 90) | `sfx_jet_flyby` | 5400 |
| `SP_CoalitionParadrop` | `spawn_ocl` | OCL `OCL_ParadropCoalition` within spread 32 (cursor 70), passable placement, underwater reject=True | `sfx_jet_flyby` | 4500 |
| `SP_CoalitionRecon` | `area_reveal` | reveal radius 200 = cursor 200 for 300t (temporary shroud clear; castable in fog) | `sfx_radar_alert` | 1800 |
| `SP_SyndicateArtillery` | `artillery_barrage` | spread 80+splash 28 ≤ cursor 110; 16 shells, 30t travel, dmg 190 | `sfx_artillery` | 5400 |
| `SP_SyndicateMines` | `minefield` | 24 mines at ≤68 radius (cursor 90), trigger 16, blast 20, dmg 130, arm 30t | `sfx_jet_flyby` | 4500 |
| `SP_SyndicateEMP` | `emp_pulse` | radius 130 = cursor 130, delay 15t, disable enemy vehicles/structures 450t (ENEMIES) | `sfx_emp_pulse` | 6300 |
| `SP_InsurgentAmbush` | `spawn_ocl` | OCL `OCL_AmbushInsurgents` within spread 32 (cursor 80), passable placement, underwater reject=True | `sfx_build_place` | 4500 |
| `SP_InsurgentRepair` | `repair_zone` | radius 120 = cursor 120, 40 HP every 15t for 150t (max 400 HP) | `sfx_repair` | 3600 |

### Exact Tick Schedule Rules (`POWER_SCHEDULE_RULES` from `power_params.py`)

- **`salvo_spawn_ticks`:** For salvo of count N with interval_ticks I starting at t0: rocket/shell i spawns at t0 + i*I for i in range(N) (i = 0..N-1 half-open). First at t0, last at t0 + (N-1)*I, span between first and last = (N-1)*I ticks (NOT N*I).
- **`periodic_pulses`:** For area effect with duration_ticks D and pulse_interval_ticks P (D % P == 0): num_pulses = D // P (exact integer), pulses fire at t0 + (k+1)*P for k in range(num_pulses) (k = 0..num_pulses-1 half-open). Pulses at t0+P, t0+2P, ..., t0+D — NEVER include an extra pulse at t0+0 AND t0+D (inclusive endpoints would give D/P + 1 pulses). Total damage/heal per target = num_pulses * amount.
- **`airstrike_bombs`:** For bombs_per_jet B along line from -line_half_length to +line_half_length: bomb j at offset -L + j*(2*L)/(B-1) for j in range(B) in Fixed math (exact for B=5, L=42 -> offsets -42, -21, 0, +21, +42). Jet k drops bombs at t0_k + b*bomb_interval_ticks for b in range(B).
- **`missile_impact_tick`:** Missile strike impact_tick = cast_tick + launch_delay_ticks + flight_ticks (= cast + 30 + 150 = cast + 180 ticks = 6.0 s total after cast). Blast ring r detonates at impact_tick + ring.delay_ticks.

- **Mine mechanics (shared between `Cluster Mines` power and `EMP Defense Mines` upgrade):** `Mine` entities arm after `arm_ticks`, trigger on enemy ground unit entering `trigger_radius`, apply AoE damage (`EXPLOSION` hard-step within `blast_radius`) and/or `EMP` status for `emp_ticks` if `emp_ticks > 0` (upgrade EMP mines set `emp_ticks = 150` and low damage 25; Cluster Mines set `emp_ticks = 0` pure explosive). On detonation mine entity is removed once.
- **Cash Bounty (`SCIENCE_INS_BOUNTY` passive):** owning science sets player bounty percent to **20%** (`0.2`); on enemy kill of a completed (not under-construction) object award integer **`ceil(victim_build_cost * 0.2)`** dollars to killer's player treasury with `GUI:AddCash` floating popup event (exact C++ `Player::doBountyForKill` formula and under-construction exclusion).

## 15. Victory Conditions (Verified `VICTORY_NOBUILDINGS`)

- Active victory mode set at `startNewGame` is **`VICTORY_NOBUILDINGS`** (`GameLogic.cpp:1687`), not units+buildings.
- A player is **defeated** when they have **zero living team structures with both `STRUCTURE` and `MP_COUNT_FOR_VICTORY`** (`VictoryConditions.cpp:325-356`, `Team.cpp:1709-1724`). All **32 playable buildings** carry both flags (including `InsurgentDemoTrap`); **no units** and **no tech/civilian/world buildings** carry `MP_COUNT_FOR_VICTORY`. **Keeping units alive after losing all playable buildings does not prevent defeat.**
- Last surviving alliance wins (`!multipleAlliancesExist()`); `markAllianceVictorious` marks **all allies of the winner — including already-defeated allies — victorious**. Port elimination rule: mark defeated player `eliminated`, stop income/power/production, evacuate containers then destroy remaining owned entities via standard death cleanup in ascending `EntityId` order (no zombie structures generating cash), evaluate surviving alliance groups deterministically; in single-player show defeat screen when local human eliminated and score/victory screen on alliance victory.

## 16. Map Coordinate, Terrain, Lighting & Weather Mapping (Exact)

- **Height:** world Z = `height_byte × 0.625` (`MAP_HEIGHT_SCALE = MAP_XY_FACTOR/16 = 0.625`, range 0..159.375).
- **Grid ↔ world XY:** height-grid vertex `(gx, gy)` is at world **`((gx - border) * 10, (gy - border) * 10)`** with `border = 10` → playable cell `(px, py)` height sits at grid `(px+10, py+10)` and world `(px*10, py*10)`. Bilinear height at world `(x, y)` samples grid coordinate `(x/10 + 10, y/10 + 10)` (`x/10 = fx`). **No 10× offset on objects:** `.map` `ObjectsList` `x,y,z`, waypoint coordinates, and polygon trigger vertices (int world units) are **already in world units** read verbatim. Playable extent `0..playable_w*10`, `0..playable_h*10`.
- **Terrain splat mapping (legacy tile encoding bug fixed):** generator `tile_indices` values are class intervals `[0,16)` = class 0, `[16,32)` = class 1, `[32,48)` = class 2 (`first_tile = 0, 16, 32`, `num_tiles = 16`). C++ `tileNdx >> 2` mistakenly collapsed class 1 & 2 into texture class 0 in legacy W3D while radar preview showed all 3. **Port rule:** map cell's terrain class = class whose `[first_tile, first_tile + num_tiles)` interval contains `tile_index` (restore intended 3-class biomes matching radar preview!), and sub-tile variant `(tile_index - first_tile)` (`0..15`) indexes 4×4 sub-tile UVs in that class's 256×256 terrain texture (`Terrain.ini` `Texture` name converted from TGA to PNG).
- **Lighting:** `times_of_day` slot order in `map_reader` (`terrain_main`, `object_main`, `object_1`, `object_2`, `terrain_1`, `terrain_2`) matches C++ parser byte order exactly. `shadow_color` is **ARGB** (store raw u32; convert ARGB → RGBA Color in Godot view). `time_of_day` enum 1=MORNING, 2=AFTERNOON, 3=EVENING, 4=NIGHT. All 4 TOD slots in generated maps hold identical light specs (sun + fill + zero), so `times_of_day[0]['terrain_main']` is exact.
- **Weather fix:** `world_dict['weather']` is ASCII `'NORMAL'`/`'SNOW'` (C++ wanted int 0/1 so legacy ignored `'SNOW'` on Frostline Ridge). Port reads string directly: `'SNOW'` activates snow weather particles & snow tint.
- **Water:** water surface world Z = `point(0).z` of highest water polygon trigger (`TerrainLogic` rule). Only `Emerald_Crossing` and `Campaign_China` have water (`WaterArea_River` rectangle `(0,700,24)`–`(1600,900,24)`, surface Z = **24.0**). Ground locomotors have `Surfaces = GROUND` only → **blocked from entering water cells**; air locomotors (`AIR`) fly over water but cannot land on water. Zero bridges are placed on any map (bridge pathfind layers & road rendering **cut from v1** — verified `any_bridge_objects_placed_on_maps` / `any_nonzero_blend_indices_on_maps` below).
- Programmatic map checks: `any_bridge_objects_placed_on_maps = False`, `any_nonzero_blend_indices_on_maps = False`. **Port start-spawn rule:** spawn faction `starting_building` + `starting_unit` at `Player_N_Start` only if no player-owned `hq` structure is already pre-placed near that start (campaign maps pre-place HQ + dozer/worker at starts — prevents double HQ spawns).

## 17. Ranks, Sciences, Unit Veterancy & Player XP

- **Verified initial rank & science points:** `Player::resetRank` sets Rank 1, skill points 0, `levelUp = 800`, and initial science purchase points = **`IntrinsicSciencePurchasePoints` (1) + `RankInfo(1).SciencePurchasePointsGranted` (1) = 2 unspent science points immediately at match start**. `PlayerTemplate.ini` grants `IntrinsicSciences` (`SCIENCE_AMERICA` / `SCIENCE_CHINA` / `SCIENCE_GLA`) always owned.
- **Legacy inertness found:** `IsTrainable` defaults FALSE and `ExperienceValue`/`SkillPointValue` default 0 → units gain 0 veterancy XP and kills award **0 player XP**, so rank stayed 1 forever in legacy.
- **`PurchaseScienceCommandSetRank1/3/8` truth:** **not** rank-threshold-selected! C++ populates all 3 arrays simultaneously (`ControlBar::populatePurchaseScience`), which is why `Rank8` duplicated a Rank3 button. C++ purchase condition is only `!hasScience && prereqs_ok && cost <= unspent_SPP` (`cost == 0` rejected; all sciences have `PrerequisiteSciences` none and grantable cost = 1).
- **Native General Powers panel (locked):** lists local player's 3 faction grantable sciences **exactly once** (all 3 visible at once, no rank gating, no duplicates), enabled iff `!owned && cost <= unspent_SPP`. Purchase deducts `point_cost` SPP (`PlayerCommand::PurchaseScience`), adds science to player state, starts cooldown 0 for active power or applies passive Cash Bounty. Science icons use mapped power cameo (and `Cam_SH_Crate` for Cash Bounty) instead of all-star `Cam_SH_Star`.
- **Port-defined veterancy & rank XP formulas (fixing 0-value defaults transparently labeled in `port_defined_constants.json`):**
  - Player rank XP on enemy kill of completed entity = **`max(1, victim_cost // 4)`** skill points (rank-up at `SkillPointsNeeded` 800/2000/3600/5600, adding `SciencePurchasePointsGranted` per rank reached; rank capped at 5).
  - Unit veterancy (armed combat units `kind` in infantry/vehicle/aircraft/heli/hero with weapon — excludes dozers/harvesters/unarmed): 4 levels (`Regular` 0, `Veteran` 1, `Elite` 2, `Heroic` 3 per `GameCommon.h`), cumulative unit XP thresholds **`[0, 100, 250, 500]`**, kill XP awarded to killer unit = **`max(10, victim_cost // 10)`**, weapon damage multiplier by level = **`[1.0, 1.1, 1.2, 1.3]`** (+10%/level — port-defined since legacy had no veterancy `WeaponBonus` INIs).

## 18. Aircraft, Helicopters & Input/Camera/Skirmish Defaults

- **Aircraft verified:** 3 `kind == 'aircraft'` jets (`CoalitionStrikeJet`, `CoalitionStealthBomber`, `SyndicateInterceptor`) get `JetAIUpdate` (`MinHeight = 5.0`, `OutOfAmmoDamagePerSecond = 0%`) and `LocoJet` (`Speed = 145`, `MinSpeed = 45`, `PreferredHeight = 110`, `TurnRate = 140`, `MinTurnSpeed = 70`); `CoalitionGunship` is `kind == 'heli'` (`LocoHeli`, `Speed = 95`, `PreferredHeight = 75`, hover) with normal `AIUpdateInterface`.
- **Airfields/rearm in legacy:** airfields have no `FS_AIRFIELD` KindOf and no parking behavior; jet weapons default `AUTO_RELOAD` so clips auto-refill **in flight** (jet `ClipReloadTime` 4000 ms → **120 ticks**, bomber 6000 ms → **180 ticks**; clip sizes 2 / 1 / 2). Jets never land on runways in legacy; on idle after attack they fly to cached producer location and idle-loiter. Port `JetFlightAI` implements clean `CruiseLoiter`/`EngageTarget`/`ReturnHome` orbiting at `PreferredHeight` around cached home airfield position (still orbits last home pos if airfield lost), in-flight clip auto-reload, never 0 airspeed (`MinSpeed` 45 enforced — `MinTurnSpeed` 70 while turning). Helicopters hover/stop mid-air at height 75 above terrain.

### Camera & Mouse Verified Constants (from `GameData.ini`/`View`/`LookAtXlat`)

- **User camera height clamp:** `MinCameraHeight` = **120.0**, `MaxCameraHeight` = **380.0**, initial user height above ground (`setZoomToDefault`) = **380.0** — note `CameraHeight = 280` in `GameData.ini` is NOT user camera height (scripted path only). Default pitch = **37.5°**, yaw **0.0°**, FOV **50.0°**, pitch clamp **[0.1, 89.9]°**.
- Wheel zoom = **10.0** world units per notch (`MOUSE_WHEEL_DELTA = 120`), clamped `[120, 380]`. Edge scroll within **3 px**; middle-drag yaw/pitch `0.01 rad/px`; middle-click reset within **5 px** and **167 ms**.
- Click vs drag tolerance (`Mouse.ini`): **8 px** horizontal / `12` 3D and **100 ms** (`DragTolerance = 8`, `DragToleranceMS = 100`). Box select drag starts after >8 px and **excludes structures and non-local units**. Double-click interval **500 ms** (OS default). **Alt + double-click** selects matching type across **whole map**; plain double-click across **screen**.
- **Mouse button scheme:** legacy default `m_useAlternateMouse = FALSE` meant left-click context orders and right-click deselect; `useAlternateMouse = true` gives standard right-click context orders with RMB-drag still scrolling. Port supports both with `use_alternate_mouse` Options checkbox — **port default `true`** (standard right-click orders; RMB-drag scroll works in both modes via 8 px / 100 ms threshold).
- **Legacy hotkey bugs replaced by clean port keymap:** legacy `A` bound stuck `BEGIN_FORCEATTACK` (not attack-move), `X` mislabeled Guard ran Scatter, Left/Right scrolled AND rotated simultaneously, Shift-add & control groups & button hotkeys unbound. Port defines a complete, pairwise non-conflicting default keymap in `port_defined_constants.json` (`PORT_DEFINED['controls']`, verified unique by Python test below), all rebindable via Godot `InputMap` + Hotkeys screen. Arrow keys scroll camera only; `Q`/`E` rotate camera; `A` Attack-Move (cancelable target cursor), `F` Force-Attack ground (cancelable cursor), `G` Guard, `S` Stop, `X` Scatter, `D` Evacuate, `Ctrl+A` Select All combat units, `W` Select Matching on screen, `B` select next builder, `.` (`PERIOD`) / `Ctrl+I` idle worker, `H` view HQ, `Space` last radar event, `Home` camera reset, `Esc` pause menu, groups `0..9` with `Ctrl` assign / `Shift` add / tap select / double-tap center, bookmarks `F5..F8` / `Shift+F5..F8`.

### Skirmish & Campaign Menu Options (Verified)

- Skirmish slots: slot 0 Human (`TextEntryPlayerName` maxlen 20); per-slot AI difficulty choices `Open`, `Closed`, `Easy AI` (`DIFFICULTY_EASY` 0), `Medium AI` (`DIFFICULTY_NORMAL` 1), `Hard AI` (`DIFFICULTY_HARD` 2) — **per-slot only, no global skirmish difficulty**. Active slots restricted to map `num_players` (2/4/6).
- Dropdowns: faction `Random` + 3 clean side names (`Allied Coalition`, `Iron Syndicate`, `Desert Insurgents` via `SIDE:` keys); color `Color:Random` + 8 `Multiplayer.ini` colors (no duplicate color assignments — UI disables taken colors or validates); team `None` (`Team:0`) + `Team 1`..`Team 4`; starting cash `$5000 / $10000 (default) / $20000 / $50000`.
- `Limit Superweapons` checkbox now functionally caps each player at **1** superweapon structure (port fix for dead legacy checkbox). Legacy `SliderGameSpeed` (15–60) was actually max render FPS — expose FPS cap honestly in Options > Video. Skirmish W/L/Streak stats saved to `user://skirmish.cfg`.
- Campaign `DifficultySelect` (`Easy`/`Medium`/`Hard` radio buttons) applies campaign AI difficulty (`EASY`/`NORMAL`/`HARD`) and persists preference.

## 19. All 14 Upgrade Effects (Single-Source Specification)

Rendered from `UPGRADE_EFFECTS` (`tools/asset_gen/godot_port/upgrade_effects.py`) + parsed `Upgrade.ini` (cost/build ticks) + `upgrade_purchase_sites` (purchasing buildings). Every roster upgrade appears exactly once:

| Upgrade | Prereq | Cost | Build ticks | Kind | Purchasing buildings | Truthful description | Params (JSON) |
|---|---|---:|---:|---|---|---|---|
| `Upgrade_InfantryCaptureBuilding` | — | $1000 | 300 | `unlock_capture` | `CoalitionBarracks`, `InsurgentTrainingCamp`, `SyndicateGarrison` | Allows infantry to capture enemy and neutral structures (units with Capture ability). | `{}` |
| `Upgrade_AmericaSupplyLines` | — | $1000 | 600 | `auto_deposit_bonus` | `CoalitionTacticalOps` | Boosts Coalition supply drop income by 10% (Supply Drop Pad payouts increase by 10%). | `{"bonus_bps": 1000}` |
| `Upgrade_AmericaChemicalSuits` | — | $1000 | 600 | `damage_type_resist` | `CoalitionTacticalOps` | Makes Coalition infantry immune to poison damage and halves flame damage. | `{"armor_override": {"POISON": "0"}, "damage_mult": {"FLAME": "0.5"}, "target_kinds": ["infantry"]}` |
| `Upgrade_CoalitionComposite` | — | $1800 | 900 | `damage_taken_mult` | `CoalitionTacticalOps` | Upgrades armor thickness on Coalition vehicles, reducing damage taken by 20%. | `{"mult": "0.8", "target_kinds": ["vehicle"]}` |
| `Upgrade_ChinaEMPMines` | — | $1500 | 750 | `emp_mines_deploy` | `SyndicatePropagandaTower` | Deploys EMP mines around existing Syndicate base structures and unlocks a deployable EMP minefield command ($500, 90s cooldown). Mines disable vehicles and infantry hit for 5s. | `{"ability_cooldown_ticks": 2700, "ability_cost": 500, "ability_spread_radius": "60", "arm_ticks": 30, "blast_radius": "70", "emp_ticks": 150, "explosion_damage": 25, "mines_per_ability": 6, "ring_max_mines_per_structure": 8, "ring_perimeter_spacing": "80", "ring_radius_padding": "40", "ring_structures": true, "trigger_radius": "24"}` |
| `Upgrade_Nationalism` | — | $2000 | 900 | `cohesion_aura` | `SyndicatePropagandaTower` | Grants Syndicate combat units +20% weapon damage while grouped with at least 3 nearby friendly combat units (within 120 range). | `{"applies_to_sides": ["China"], "check_interval_ticks": 15, "cohesion_radius": "120", "damage_mult": "1.2", "exclude_kinds": ["dozer", "harvester"], "min_group_size": 3, "speed_mult": "1.0"}` |
| `Upgrade_Fanaticism` | `Upgrade_Nationalism` | $2000 | 900 | `cohesion_aura` | `SyndicatePropagandaTower` | Upgrades Squad Discipline's formation bonus to +35% weapon damage and adds +15% movement speed while in formation. Requires Squad Discipline. | `{"applies_to_sides": ["China"], "check_interval_ticks": 15, "cohesion_radius": "120", "damage_mult": "1.35", "exclude_kinds": ["dozer", "harvester"], "min_group_size": 3, "speed_mult": "1.15"}` |
| `Upgrade_SyndicateDUAmmo` | — | $1800 | 900 | `damage_type_bonus` | `SyndicatePropagandaTower` | Increases damage of Syndicate armor-piercing weapons by 25%. | `{"damage_mult": "1.25", "damage_types": ["ARMOR_PIERCING"]}` |
| `Upgrade_GLAWorkerShoes` | — | $1000 | 450 | `worker_speed_and_capacity` | `InsurgentBlackMarket` | Increases Labor Worker movement speed by 25% and supply carry capacity by 1 box (from 2 to 3 boxes). | `{"extra_boxes": 1, "speed_mult": "1.25", "target_unit": "InsurgentWorker"}` |
| `Upgrade_InsurgentAPAmmo` | — | $2000 | 750 | `damage_type_bonus` | `InsurgentWarPalace` | Increases damage of Insurgent armor-piercing weapons by 25%. | `{"damage_mult": "1.25", "damage_types": ["ARMOR_PIERCING"]}` |
| `Upgrade_InsurgentJunkRepair` | — | $2000 | 900 | `out_of_combat_regen` | `InsurgentWarPalace` | Insurgent vehicles self-repair at 2% of max health per second when out of combat for 5 seconds (neither taking damage nor firing a weapon). | `{"out_of_combat_delay_ticks": 150, "regen_bps_per_second": 200, "reset_on_damage_taken": true, "reset_on_weapon_fire": true, "target_kinds": ["vehicle"]}` |
| `Upgrade_CoalitionRadar` | — | $1000 | 450 | `radar` | `CoalitionCommandHQ` | Establishes the Coalition radar network, enabling the tactical minimap when powered. | `{"side": "America"}` |
| `Upgrade_SyndicateRadar` | — | $1000 | 450 | `radar` | `SyndicateCommandCitadel` | Establishes the Syndicate radar grid, enabling the tactical minimap when powered. | `{"side": "China"}` |
| `Upgrade_InsurgentRadar` | — | $1000 | 450 | `radar` | `InsurgentCommand` | Establishes the Insurgent radar net, enabling the tactical minimap. | `{"side": "GLA"}` |
