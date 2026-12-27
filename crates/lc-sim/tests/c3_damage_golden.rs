// SPDX-License-Identifier: GPL-3.0-or-later
//! Golden-vector integration tests for `INC-C3` (armor matrix & damage/health slice).
//!
//! Every non-comment line of the hash-locked oracle stream is consumed and checked
//! (zero silent skips). Every HIT is followed by an EXPECT with 13 integer columns.

use lc_math::Fixed;
use lc_sim::{
    ArmorId, ArmorProfile, ArmorTable, BodyDamageState, CombatError, DamageInput, DamageRules,
    DamageType, DamageableSnapshot, DamageableState, UnitKindClass, calc_damage_state,
};

const ORACLE: &str = include_str!("../../../docs/godot-port/oracles/inc_c3_damage_vectors.txt");

fn p_i32(s: &str) -> Result<i32, String> {
    s.parse::<i32>().map_err(|e| format!("bad i32 {s:?}: {e}"))
}

fn p_u8(s: &str) -> Result<u8, String> {
    s.parse::<u8>().map_err(|e| format!("bad u8 {s:?}: {e}"))
}

fn p_u64(s: &str) -> Result<u64, String> {
    s.parse::<u64>().map_err(|e| format!("bad u64 {s:?}: {e}"))
}

fn p_usize(s: &str) -> Result<usize, String> {
    s.parse::<usize>()
        .map_err(|e| format!("bad usize {s:?}: {e}"))
}

fn p_bool(s: &str) -> Result<bool, String> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        other => Err(format!("bad bool flag {other:?}")),
    }
}

fn tag_counts() -> Result<(usize, usize, usize, usize, usize, usize), String> {
    let mut armor = 0;
    let mut rules = 0;
    let mut case = 0;
    let mut hit = 0;
    let mut expect = 0;
    let mut snap = 0;
    for line in ORACLE.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("ARMOR ") {
            armor += 1;
        } else if line.starts_with("RULES ") {
            rules += 1;
        } else if line.starts_with("CASE ") {
            case += 1;
        } else if line.starts_with("HIT ") {
            hit += 1;
        } else if line.starts_with("EXPECT ") {
            expect += 1;
        } else if line == "SNAPSHOT" {
            snap += 1;
        } else {
            return Err(format!("unknown oracle line: {line}"));
        }
    }
    Ok((armor, rules, case, hit, expect, snap))
}

fn build_table_and_rules() -> Result<(ArmorTable, DamageRules), String> {
    let mut sorted: Vec<(usize, ArmorProfile)> = Vec::new();
    let mut rules_raws: Option<Vec<i32>> = None;
    for line in ORACLE.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        match parts[0] {
            "ARMOR" => {
                if parts.len() != 11 {
                    return Err(format!("bad ARMOR token count {}: {line}", parts.len()));
                }
                let idx_u8 = p_u8(parts[1])?;
                let aid = ArmorId::from_index(idx_u8)
                    .ok_or_else(|| format!("bad ARMOR idx {idx_u8}: {line}"))?;
                let _default_raw = p_i32(parts[2])?;
                let mut mults = [Fixed::ZERO; 8];
                for (dt_i, tok) in parts[3..11].iter().enumerate() {
                    mults[dt_i] = Fixed::from_raw(p_i32(tok)?);
                }
                sorted.push((aid.index(), ArmorProfile::from_resolved(mults)));
            }
            "RULES" => {
                if parts.len() != 11 {
                    return Err(format!("bad RULES token count {}: {line}", parts.len()));
                }
                if rules_raws.is_some() {
                    return Err("duplicate RULES line".to_string());
                }
                let mut vals = Vec::with_capacity(10);
                for tok in &parts[1..] {
                    vals.push(p_i32(tok)?);
                }
                rules_raws = Some(vals);
            }
            _ => {}
        }
    }
    sorted.sort_by_key(|(idx, _)| *idx);
    if sorted.len() != 10 {
        return Err(format!("expected 10 ARMOR lines, got {}", sorted.len()));
    }
    for (expected_idx, (idx, _)) in sorted.iter().enumerate() {
        if *idx != expected_idx {
            return Err(format!("ARMOR idx {idx} out of order at {expected_idx}"));
        }
    }
    let rows_vec: Vec<ArmorProfile> = sorted.into_iter().map(|(_, p)| p).collect();
    let arr: [ArmorProfile; 10] = match rows_vec.try_into() {
        Ok(a) => a,
        Err(_) => return Err("expected exactly 10 armor rows".to_string()),
    };
    let table = ArmorTable::new(arr);
    let vals = rules_raws.ok_or_else(|| "missing RULES line".to_string())?;
    if vals.len() != 10 {
        return Err(format!("RULES must have 10 raw ints, got {}", vals.len()));
    }
    let rules = DamageRules {
        hazmat_target_kind: UnitKindClass::Infantry,
        hazmat_poison_armor_override: Fixed::from_raw(vals[0]),
        hazmat_flame_mult: Fixed::from_raw(vals[1]),
        composite_target_kind: UnitKindClass::Vehicle,
        composite_taken_mult: Fixed::from_raw(vals[2]),
        type_bonus_damage_type: DamageType::ArmorPiercing,
        type_bonus_mult: Fixed::from_raw(vals[3]),
        veterancy_mults: [
            Fixed::from_raw(vals[4]),
            Fixed::from_raw(vals[5]),
            Fixed::from_raw(vals[6]),
            Fixed::from_raw(vals[7]),
        ],
        cohesion_squad_mult: Fixed::from_raw(vals[8]),
        cohesion_iron_mult: Fixed::from_raw(vals[9]),
    };
    Ok((table, rules))
}

#[test]
fn c3_golden_armor_and_rules_load() -> Result<(), String> {
    let (table, rules) = build_table_and_rules()?;
    let mut armor_lines_seen = 0usize;
    let mut saw_default = false;
    for line in ORACLE.lines() {
        if !line.starts_with("ARMOR ") {
            continue;
        }
        armor_lines_seen += 1;
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() != 11 {
            return Err(format!("bad ARMOR token count {}: {line}", parts.len()));
        }
        let aidx = p_u8(parts[1])?;
        let aid = ArmorId::from_index(aidx).ok_or_else(|| format!("bad armor idx {aidx}"))?;
        let default_raw = p_i32(parts[2])?;
        let prof = table.get(aid);
        if aid == ArmorId::ArmorDefault {
            assert_eq!(default_raw, 65536);
            assert_eq!(
                ArmorProfile::from_default_and_overrides(Fixed::from_raw(default_raw), &[]),
                *prof
            );
            saw_default = true;
        }
        for (dt_i, tok) in parts[3..11].iter().enumerate() {
            let dt = DamageType::ALL
                .get(dt_i)
                .copied()
                .ok_or_else(|| format!("bad dt idx {dt_i}"))?;
            assert_eq!(
                prof.multiplier(dt).to_raw(),
                p_i32(tok)?,
                "armor {aidx} dt {dt_i}"
            );
        }
    }
    assert_eq!(armor_lines_seen, 10);
    assert!(saw_default);
    let counts = tag_counts()?;
    assert_eq!(counts, (10, 1, 249, 1561, 1561, 547));
    assert_eq!(rules.hazmat_target_kind, UnitKindClass::Infantry);
    assert_eq!(rules.composite_target_kind, UnitKindClass::Vehicle);
    assert_eq!(rules.type_bonus_damage_type, DamageType::ArmorPiercing);
    assert_eq!(rules.hazmat_poison_armor_override.to_raw(), 0);
    assert_eq!(rules.hazmat_flame_mult.to_raw(), 32768);
    assert_eq!(rules.composite_taken_mult.to_raw(), 52429);
    assert_eq!(rules.type_bonus_mult.to_raw(), 81920);
    assert_eq!(
        rules.veterancy_mults.map(Fixed::to_raw),
        [65536, 72090, 78643, 85197]
    );
    assert_eq!(rules.cohesion_squad_mult.to_raw(), 78643);
    assert_eq!(rules.cohesion_iron_mult.to_raw(), 88474);
    Ok(())
}

fn check_expect(
    out: &lc_sim::DamageOutcome,
    st: &DamageableState,
    ep: &[&str],
) -> Result<(), String> {
    let final_amount = p_i32(ep[1])?;
    let hp_before = p_i32(ep[2])?;
    let hp_after = p_i32(ep[3])?;
    let hp_lost = p_i32(ep[4])?;
    let old_state = p_u8(ep[5])?;
    let new_state = p_u8(ep[6])?;
    let eff_dead = p_u8(ep[7])?;
    let died = p_u8(ep[8])?;
    let damage_cb = p_u8(ep[9])?;
    let state_chg = p_u8(ep[10])?;
    let last_tick = p_u64(ep[11])?;
    let cb_count = p_u64(ep[12])?;
    let death_count = p_u64(ep[13])?;

    assert_eq!(
        out.final_amount.to_raw(),
        final_amount,
        "final_amount mismatch"
    );
    assert_eq!(out.hp_before.to_raw(), hp_before, "hp_before mismatch");
    assert_eq!(out.hp_after.to_raw(), hp_after, "hp_after mismatch");
    assert_eq!(out.hp_lost.to_raw(), hp_lost, "hp_lost mismatch");
    assert_eq!(out.old_state as u8, old_state, "old_state mismatch");
    assert_eq!(out.new_state as u8, new_state, "new_state mismatch");
    assert_eq!(
        u8::from(out.effectively_dead),
        eff_dead,
        "effectively_dead mismatch"
    );
    assert_eq!(u8::from(out.died), died, "died mismatch");
    assert_eq!(
        u8::from(out.damage_callback),
        damage_cb,
        "damage_callback mismatch"
    );
    assert_eq!(
        u8::from(out.state_changed),
        state_chg,
        "state_changed mismatch"
    );
    assert_eq!(
        st.last_damage_tick(),
        last_tick,
        "last_damage_tick mismatch"
    );
    assert_eq!(
        st.damage_callback_count(),
        cb_count,
        "damage_callback_count mismatch"
    );
    assert_eq!(
        st.death_event_count(),
        death_count,
        "death_event_count mismatch"
    );

    assert_eq!(
        st.current_hp(),
        out.hp_after,
        "state current_hp != outcome hp_after"
    );
    assert_eq!(
        st.damage_state(),
        out.new_state,
        "state damage_state != outcome new_state"
    );
    assert_eq!(
        st.is_effectively_dead(),
        out.effectively_dead,
        "state effectively_dead != outcome"
    );
    if out.damage_callback {
        assert_eq!(
            st.prev_hp(),
            out.hp_before,
            "state prev_hp != outcome hp_before on damage_callback"
        );
    }
    assert!(st.death_event_count() <= 1, "death_event_count exceeded 1");
    assert!(
        st.current_hp().to_raw() >= 0 && st.current_hp().to_raw() <= st.max_hp().to_raw(),
        "current_hp outside [0, max_hp]"
    );
    assert!(st.prev_hp().to_raw() >= 0 && st.prev_hp().to_raw() <= st.max_hp().to_raw());
    assert_eq!(
        out.hp_lost,
        out.hp_before - out.hp_after,
        "hp_lost not hp_before - hp_after"
    );
    Ok(())
}

fn run_all_sequences(with_snapshot: bool) -> Result<(), String> {
    let (table, rules) = build_table_and_rules()?;
    let mut iter = ORACLE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let mut case_count = 0usize;
    let mut hit_count = 0usize;
    let mut expect_count = 0usize;
    let mut snap_count = 0usize;
    let mut state_opt: Option<DamageableState> = None;
    let mut twin_opt: Option<DamageableState> = None;

    while let Some(line) = iter.next() {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts[0] {
            "CASE" => {
                if parts.len() != 5 {
                    return Err(format!("bad CASE token count {line}"));
                }
                case_count += 1;
                let _case_id = p_usize(parts[1])?;
                let max_hp_raw = p_i32(parts[2])?;
                let init_hp_raw = p_i32(parts[3])?;
                let aidx = p_u8(parts[4])?;
                let aid = ArmorId::from_index(aidx)
                    .ok_or_else(|| format!("bad CASE armor idx {aidx}"))?;
                let st = DamageableState::new(
                    Fixed::from_raw(max_hp_raw),
                    Fixed::from_raw(init_hp_raw),
                    aid,
                )
                .map_err(|e| format!("CASE new failed {line}: {e}"))?;
                let expected_init = init_hp_raw.clamp(0, max_hp_raw);
                assert_eq!(st.max_hp().to_raw(), max_hp_raw);
                assert_eq!(st.current_hp().to_raw(), expected_init);
                assert_eq!(st.prev_hp(), st.current_hp());
                assert_eq!(st.armor_id(), aid);
                assert_eq!(
                    st.damage_state(),
                    calc_damage_state(st.current_hp(), st.max_hp())
                );
                assert_eq!(st.is_effectively_dead(), expected_init <= 0);
                assert_eq!(st.last_damage_tick(), 0);
                assert_eq!(st.damage_callback_count(), 0);
                assert_eq!(st.death_event_count(), 0);
                if with_snapshot {
                    let init_snap = st.to_snapshot();
                    let init_json = serde_json::to_string(&init_snap)
                        .map_err(|e| format!("initial snapshot serde to_string failed: {e}"))?;
                    let init_snap2: DamageableSnapshot = serde_json::from_str(&init_json)
                        .map_err(|e| format!("initial snapshot serde from_str failed: {e}"))?;
                    assert_eq!(init_snap2, init_snap);
                    let twin = DamageableState::from_snapshot(&init_snap2)
                        .map_err(|e| format!("initial snapshot restore failed: {e}"))?;
                    assert_eq!(twin.state_bytes(), st.state_bytes());
                    assert_eq!(twin.state_hash(), st.state_hash());
                    twin_opt = Some(twin);
                }
                state_opt = Some(st);
            }
            "HIT" => {
                if parts.len() != 12 {
                    return Err(format!("bad HIT token count {line}"));
                }
                hit_count += 1;
                let st = state_opt
                    .as_mut()
                    .ok_or_else(|| "HIT before CASE".to_string())?;
                let dt = DamageType::ALL
                    .get(p_usize(parts[1])?)
                    .copied()
                    .ok_or_else(|| "bad damage type idx".to_string())?;
                let base = p_i32(parts[2])?;
                let kind = UnitKindClass::ALL
                    .get(p_usize(parts[3])?)
                    .copied()
                    .ok_or_else(|| "bad unit kind idx".to_string())?;
                let uc = p_bool(parts[4])?;
                let vet = p_u8(parts[5])?;
                let hz = p_bool(parts[6])?;
                let comp = p_bool(parts[7])?;
                let tb = p_bool(parts[8])?;
                let sq = p_bool(parts[9])?;
                let ir = p_bool(parts[10])?;
                let tick = p_u64(parts[11])?;
                let input = DamageInput {
                    damage_type: dt,
                    base_damage: Fixed::from_raw(base),
                    target_kind: kind,
                    target_under_construction: uc,
                    veterancy_level: vet,
                    target_has_hazmat: hz,
                    target_has_composite: comp,
                    attacker_has_type_bonus: tb,
                    cohesion_squad_active: sq,
                    cohesion_iron_active: ir,
                };
                let pre_bytes = st.state_bytes();
                let pre_hash = st.state_hash();
                let outcome = st.apply_damage(&input, &table, &rules, tick);

                let expect_line = iter
                    .next()
                    .ok_or_else(|| "HIT without following EXPECT".to_string())?;
                expect_count += 1;
                let eparts: Vec<&str> = expect_line.split(' ').collect();
                if eparts.len() != 14 || eparts[0] != "EXPECT" {
                    return Err(format!("HIT not followed by EXPECT: {expect_line}"));
                }
                check_expect(&outcome, st, &eparts)?;
                if !outcome.damage_callback {
                    if st.state_bytes() != pre_bytes {
                        return Err(format!("state bytes mutated on zero/corpse hit at {line}"));
                    }
                    assert_eq!(
                        st.state_hash(),
                        pre_hash,
                        "state hash mutated on zero/corpse hit at {line}"
                    );
                } else {
                    assert_ne!(
                        &st.state_bytes()[0..4],
                        &pre_bytes[0..4],
                        "current_hp bytes unchanged on damage_callback at {line}"
                    );
                }

                if with_snapshot {
                    let rst = twin_opt
                        .as_mut()
                        .ok_or_else(|| "restored twin missing".to_string())?;
                    let routcome = rst.apply_damage(&input, &table, &rules, tick);
                    assert_eq!(routcome, outcome, "twin outcome mismatch on {line}");
                    if rst.state_bytes() != st.state_bytes() {
                        return Err(format!("twin state_bytes diverged on {line}"));
                    }
                    assert_eq!(
                        rst.state_hash(),
                        st.state_hash(),
                        "twin state_hash diverged on {line}"
                    );
                }
            }
            "SNAPSHOT" => {
                if parts.len() != 1 {
                    return Err(format!("bad SNAPSHOT token count {line}"));
                }
                snap_count += 1;
                if with_snapshot {
                    let st = state_opt
                        .as_ref()
                        .ok_or_else(|| "SNAPSHOT before CASE".to_string())?;
                    let snap = st.to_snapshot();
                    let round = DamageableState::from_snapshot(&snap)
                        .map_err(|e| format!("snapshot from_snapshot failed: {e}"))?;
                    assert_eq!(round, *st, "snapshot restore not equal to state");
                    assert_eq!(round.state_bytes(), st.state_bytes());
                    assert_eq!(round.state_hash(), st.state_hash());
                    let json = serde_json::to_string(&snap)
                        .map_err(|e| format!("snapshot serde to_string failed: {e}"))?;
                    let snap2: DamageableSnapshot = serde_json::from_str(&json)
                        .map_err(|e| format!("snapshot serde from_str failed: {e}"))?;
                    assert_eq!(snap2, snap, "serde_json snapshot roundtrip mismatch");
                    let round_json = DamageableState::from_snapshot(&snap2)
                        .map_err(|e| format!("snapshot from_snapshot(json) failed: {e}"))?;
                    assert_eq!(round_json, *st, "json snapshot restore not equal to state");
                    assert_eq!(round_json.state_bytes(), st.state_bytes());
                    assert_eq!(round_json.state_hash(), st.state_hash());

                    // Replace twin with the mid-sequence serde_json-restored state so all
                    // subsequent real oracle HITs in this CASE step the restored twin.
                    twin_opt = Some(round_json.clone());

                    // Also probe future dynamics on cloned pair so terminal SNAPSHOTs are tested.
                    // ArmorPiercing is non-zero across all 10 armors so living targets mutate state.
                    let probe = DamageInput {
                        damage_type: DamageType::ArmorPiercing,
                        base_damage: Fixed::from_raw(7 * 65536),
                        target_kind: UnitKindClass::Vehicle,
                        target_under_construction: false,
                        veterancy_level: 0,
                        target_has_hazmat: false,
                        target_has_composite: false,
                        attacker_has_type_bonus: false,
                        cohesion_squad_active: false,
                        cohesion_iron_active: false,
                    };
                    let probe_tick = st.last_damage_tick().saturating_add(999);
                    let mut branch_orig = st.clone();
                    let mut branch_restored = round_json;
                    let out_orig = branch_orig.apply_damage(&probe, &table, &rules, probe_tick);
                    let out_restored =
                        branch_restored.apply_damage(&probe, &table, &rules, probe_tick);
                    assert_eq!(out_orig, out_restored, "snapshot probe outcome mismatch");
                    assert_eq!(
                        branch_orig.state_bytes(),
                        branch_restored.state_bytes(),
                        "snapshot probe state_bytes mismatch"
                    );
                    assert_eq!(
                        branch_orig.state_hash(),
                        branch_restored.state_hash(),
                        "snapshot probe state_hash mismatch"
                    );
                }
            }
            "ARMOR" | "RULES" => {}
            other => return Err(format!("unknown tag in oracle stream: {other}")),
        }
    }
    assert_eq!(
        (case_count, hit_count, expect_count, snap_count),
        (249, 1561, 1561, 547)
    );
    Ok(())
}

#[test]
fn c3_golden_state_machine_matches_all_sequences() -> Result<(), String> {
    run_all_sequences(false)
}

#[test]
fn c3_snapshot_roundtrip_preserves_hashes_and_future_sequences() -> Result<(), String> {
    run_all_sequences(true)
}

#[test]
fn c3_state_bytes_canonical_layout_all_fields() -> Result<(), String> {
    let (table, rules) = build_table_and_rules()?;
    let mut st = DamageableState::new(
        Fixed::from_raw(500 * 65536),
        Fixed::from_raw(500 * 65536),
        ArmorId::ArmorVehicleMedium,
    )
    .map_err(|e| e.to_string())?;
    let input = DamageInput {
        damage_type: DamageType::ArmorPiercing,
        base_damage: Fixed::from_raw(100 * 65536),
        target_kind: UnitKindClass::Vehicle,
        target_under_construction: false,
        veterancy_level: 1,
        target_has_hazmat: false,
        target_has_composite: true,
        attacker_has_type_bonus: true,
        cohesion_squad_active: true,
        cohesion_iron_active: false,
    };
    let out1 = st.apply_damage(&input, &table, &rules, 0x0102_0304_0506_0708);
    let out2 = st.apply_damage(&input, &table, &rules, 0x0102_0304_0506_0709);
    assert!(out1.damage_callback && out2.damage_callback);
    assert_eq!(st.damage_callback_count(), 2);

    let b = st.state_bytes();
    assert_eq!(b.len(), 39);
    assert_eq!(&b[0..4], &st.current_hp().to_raw().to_le_bytes()[..]);
    assert_eq!(&b[4..8], &st.prev_hp().to_raw().to_le_bytes()[..]);
    assert_eq!(&b[8..12], &st.max_hp().to_raw().to_le_bytes()[..]);
    assert_eq!(b[12], st.armor_id() as u8);
    assert_eq!(b[13], st.damage_state() as u8);
    assert_eq!(b[14], u8::from(st.is_effectively_dead()));
    assert_eq!(&b[15..23], &st.last_damage_tick().to_le_bytes()[..]);
    assert_eq!(&b[23..31], &st.damage_callback_count().to_le_bytes()[..]);
    assert_eq!(&b[31..39], &st.death_event_count().to_le_bytes()[..]);
    assert_eq!(
        st.state_hash(),
        lc_math::xxhash64(0x0000_0000_C351_7E01, &b)
    );

    let snap = st.to_snapshot();
    assert_eq!(snap.format_version, lc_sim::COMBAT_SNAPSHOT_FORMAT_VERSION);
    assert_eq!(snap.current_hp, st.current_hp().to_raw());
    assert_eq!(snap.prev_hp, st.prev_hp().to_raw());
    assert_eq!(snap.max_hp, st.max_hp().to_raw());
    assert_eq!(snap.armor_id, st.armor_id());
    assert_eq!(snap.damage_state, st.damage_state());
    assert_eq!(snap.effectively_dead, st.is_effectively_dead());
    assert_eq!(snap.last_damage_tick, st.last_damage_tick());
    assert_eq!(snap.damage_callback_count, st.damage_callback_count());
    assert_eq!(snap.death_event_count, st.death_event_count());

    // Independent single-field roundtrip & hash sensitivity (each field MUST affect state hash).
    let mut v_prev = snap.clone();
    v_prev.prev_hp = v_prev.prev_hp.saturating_sub(10);
    let r_prev = DamageableState::from_snapshot(&v_prev).map_err(|e| e.to_string())?;
    assert_eq!(r_prev.prev_hp().to_raw(), v_prev.prev_hp);
    assert_ne!(r_prev.state_hash(), st.state_hash());
    assert_eq!(
        DamageableState::from_snapshot(&r_prev.to_snapshot()).map_err(|e| e.to_string())?,
        r_prev
    );

    let mut v_tick = snap.clone();
    v_tick.last_damage_tick = 0xAABB_CCDD;
    let r_tick = DamageableState::from_snapshot(&v_tick).map_err(|e| e.to_string())?;
    assert_eq!(r_tick.last_damage_tick(), 0xAABB_CCDD);
    assert_ne!(r_tick.state_hash(), st.state_hash());

    let mut v_cb = snap.clone();
    v_cb.damage_callback_count = 42;
    let r_cb = DamageableState::from_snapshot(&v_cb).map_err(|e| e.to_string())?;
    assert_eq!(r_cb.damage_callback_count(), 42);
    assert_ne!(r_cb.state_hash(), st.state_hash());

    let mut v_max = snap.clone();
    v_max.max_hp = v_max.max_hp.saturating_add(1);
    v_max.damage_state = calc_damage_state(
        Fixed::from_raw(v_max.current_hp),
        Fixed::from_raw(v_max.max_hp),
    );
    assert_eq!(v_max.damage_state, snap.damage_state);
    let r_max = DamageableState::from_snapshot(&v_max).map_err(|e| e.to_string())?;
    assert_eq!(r_max.max_hp().to_raw(), v_max.max_hp);
    assert_ne!(r_max.state_hash(), st.state_hash());

    let mut v_armor = snap.clone();
    v_armor.armor_id = ArmorId::ArmorVehicleHeavy;
    let r_armor = DamageableState::from_snapshot(&v_armor).map_err(|e| e.to_string())?;
    assert_eq!(r_armor.armor_id(), ArmorId::ArmorVehicleHeavy);
    assert_ne!(r_armor.state_hash(), st.state_hash());

    // Dead-state canonical layout (non-zero effectively_dead=1 and death_event_count=1)
    // plus independent death_event_count hash sensitivity (0 vs 1 on a valid dead state).
    let mut dead_st = st.clone();
    let lethal = DamageInput {
        base_damage: Fixed::from_raw(5000 * 65536),
        ..input
    };
    let lethal_out = dead_st.apply_damage(&lethal, &table, &rules, 0x0102_0304_0506_070A);
    assert!(lethal_out.died);
    assert!(dead_st.is_effectively_dead());
    assert_eq!(dead_st.death_event_count(), 1);
    let db = dead_st.state_bytes();
    assert_eq!(db.len(), 39);
    assert_eq!(db[13], BodyDamageState::Rubble as u8);
    assert_eq!(db[14], 1);
    assert_eq!(&db[31..39], &1_u64.to_le_bytes()[..]);
    assert_eq!(
        dead_st.state_hash(),
        lc_math::xxhash64(0x0000_0000_C351_7E01, &db)
    );

    let mut dead_zero_dc = dead_st.to_snapshot();
    dead_zero_dc.death_event_count = 0;
    let r_dead_zero_dc =
        DamageableState::from_snapshot(&dead_zero_dc).map_err(|e| e.to_string())?;
    assert_eq!(r_dead_zero_dc.death_event_count(), 0);
    assert_ne!(r_dead_zero_dc.state_hash(), dead_st.state_hash());

    // Corruption rejection for each invalid snapshot invariant.
    let bad_version = DamageableSnapshot {
        format_version: snap.format_version + 1,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_version),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_max = DamageableSnapshot {
        max_hp: 0,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_max),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_max_neg = DamageableSnapshot {
        max_hp: -1,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_max_neg),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_zero_cb_prev = DamageableSnapshot {
        prev_hp: snap.current_hp.saturating_add(1),
        last_damage_tick: 0,
        damage_callback_count: 0,
        death_event_count: 0,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_zero_cb_prev),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_zero_cb_tick = DamageableSnapshot {
        prev_hp: snap.current_hp,
        last_damage_tick: 1,
        damage_callback_count: 0,
        death_event_count: 0,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_zero_cb_tick),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_hp = DamageableSnapshot {
        current_hp: -1,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_hp),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_hp_over = DamageableSnapshot {
        current_hp: snap.max_hp.saturating_add(1),
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_hp_over),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_prev_neg = DamageableSnapshot {
        prev_hp: -1,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_prev_neg),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_prev = DamageableSnapshot {
        prev_hp: snap.max_hp.saturating_add(1),
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_prev),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_dead_flag = DamageableSnapshot {
        effectively_dead: true,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_dead_flag),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_alive_at_zero = DamageableSnapshot {
        current_hp: 0,
        damage_state: BodyDamageState::Rubble,
        effectively_dead: false,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_alive_at_zero),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_death_when_alive = DamageableSnapshot {
        effectively_dead: false,
        death_event_count: 1,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_death_when_alive),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_death_count = DamageableSnapshot {
        death_event_count: 2,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_death_count),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_state = DamageableSnapshot {
        damage_state: BodyDamageState::Rubble,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_state),
        Err(CombatError::InvalidSnapshot)
    ));
    let bad_cb_ratio = DamageableSnapshot {
        current_hp: 0,
        prev_hp: 0,
        last_damage_tick: 0,
        damage_callback_count: 0,
        death_event_count: 1,
        effectively_dead: true,
        damage_state: BodyDamageState::Rubble,
        ..snap.clone()
    };
    assert!(matches!(
        DamageableState::from_snapshot(&bad_cb_ratio),
        Err(CombatError::InvalidSnapshot)
    ));

    assert!(matches!(
        DamageableState::new(Fixed::ZERO, Fixed::ONE, ArmorId::ArmorDefault),
        Err(CombatError::InvalidHealth)
    ));
    assert!(matches!(
        DamageableState::new(Fixed::from_raw(-1), Fixed::ONE, ArmorId::ArmorDefault),
        Err(CombatError::InvalidHealth)
    ));
    Ok(())
}
