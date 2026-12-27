// SPDX-License-Identifier: GPL-3.0-or-later
//! Lockstep wire codec and protocol safety primitives (bounds-checked, panic-free).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::fmt;

pub const MAX_DATAGRAM_BYTES: usize = 1100;
pub const MAX_COMMANDS_PER_BATCH: usize = 256;
pub const MAX_SINGLE_COMMAND_BYTES: usize = 768;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockstepBatch {
    pub sender_slot: u8,
    pub exec_tick: u64,
    pub commands: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    DatagramTooLarge(usize),
    Truncated,
    TrailingBytes,
    TooManyCommands(usize),
    CommandTooLarge(usize),
    BatchTooLarge(usize),
    InvalidMapId,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DatagramTooLarge(n) => {
                write!(f, "datagram exceeds {MAX_DATAGRAM_BYTES} bytes ({n})")
            }
            Self::Truncated => write!(f, "truncated datagram"),
            Self::TrailingBytes => write!(f, "trailing bytes after batch"),
            Self::TooManyCommands(n) => {
                write!(f, "command count {n} exceeds {MAX_COMMANDS_PER_BATCH}")
            }
            Self::CommandTooLarge(n) => {
                write!(f, "command payload {n} exceeds {MAX_SINGLE_COMMAND_BYTES}")
            }
            Self::BatchTooLarge(n) => write!(f, "encoded batch {n} bytes too large"),
            Self::InvalidMapId => write!(f, "invalid map id"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Validates a network-provided map identifier (blocks path traversal, unicode confusables, separators).
pub fn sanitize_map_id(id: &str) -> Result<String, ProtocolError> {
    if id.is_empty() || id.len() > 64 {
        return Err(ProtocolError::InvalidMapId);
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ProtocolError::InvalidMapId);
    }
    Ok(id.to_string())
}

impl LockstepBatch {
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        if self.commands.len() > MAX_COMMANDS_PER_BATCH {
            return Err(ProtocolError::TooManyCommands(self.commands.len()));
        }
        for c in &self.commands {
            if c.len() > MAX_SINGLE_COMMAND_BYTES {
                return Err(ProtocolError::CommandTooLarge(c.len()));
            }
        }
        // Header: version(1) + slot(1) + tick(8) + count(2) = 12 bytes.
        let mut out = Vec::with_capacity(64);
        out.push(1_u8);
        out.push(self.sender_slot);
        out.extend_from_slice(&self.exec_tick.to_le_bytes());
        out.extend_from_slice(&(self.commands.len() as u16).to_le_bytes());
        for c in &self.commands {
            out.extend_from_slice(&(c.len() as u16).to_le_bytes());
            out.extend_from_slice(c);
        }
        if out.len() > MAX_DATAGRAM_BYTES {
            return Err(ProtocolError::BatchTooLarge(out.len()));
        }
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_DATAGRAM_BYTES {
            return Err(ProtocolError::DatagramTooLarge(bytes.len()));
        }
        if bytes.len() < 12 {
            return Err(ProtocolError::Truncated);
        }
        if bytes[0] != 1 {
            return Err(ProtocolError::Truncated);
        }
        let sender_slot = bytes[1];
        let mut tick_bytes = [0_u8; 8];
        tick_bytes.copy_from_slice(&bytes[2..10]);
        let exec_tick = u64::from_le_bytes(tick_bytes);
        let mut cnt_bytes = [0_u8; 2];
        cnt_bytes.copy_from_slice(&bytes[10..12]);
        let count = u16::from_le_bytes(cnt_bytes) as usize;

        // Bounds-check BEFORE allocating: count cap and minimum 2 bytes per entry.
        if count > MAX_COMMANDS_PER_BATCH {
            return Err(ProtocolError::TooManyCommands(count));
        }
        if count > (bytes.len() - 12) / 2 {
            return Err(ProtocolError::Truncated);
        }

        let mut commands = Vec::new();
        let mut pos = 12_usize;
        for _ in 0..count {
            if pos + 2 > bytes.len() {
                return Err(ProtocolError::Truncated);
            }
            let mut len_bytes = [0_u8; 2];
            len_bytes.copy_from_slice(&bytes[pos..pos + 2]);
            let len = u16::from_le_bytes(len_bytes) as usize;
            pos += 2;
            if len > MAX_SINGLE_COMMAND_BYTES {
                return Err(ProtocolError::CommandTooLarge(len));
            }
            if pos + len > bytes.len() {
                return Err(ProtocolError::Truncated);
            }
            commands.push(bytes[pos..pos + len].to_vec());
            pos += len;
        }
        if pos != bytes.len() {
            return Err(ProtocolError::TrailingBytes);
        }
        Ok(Self {
            sender_slot,
            exec_tick,
            commands,
        })
    }
}

/// Deterministic canonical ordering of decoded command entries `(sender_slot, seq, payload)`.
/// Defines a total order on `(slot, seq, payload_bytes)` so the result never depends on packet
/// arrival order. Entries sharing identical `(slot, seq)` are ordered deterministically by their
/// payload bytes; callers that deduplicate by `(slot, seq)` may also drop exact duplicates before
/// execution.
pub fn canonical_sort_commands(items: &mut [(u8, u32, Vec<u8>)]) {
    items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_id_sanitizer_blocks_traversal_and_injection() {
        assert_eq!(
            sanitize_map_id("Dustbowl_Valley-2"),
            Ok("Dustbowl_Valley-2".to_string())
        );
        for bad in [
            "",
            "..",
            "../etc",
            "a/b",
            "a\\b",
            "a.b",
            "a b",
            "map:1",
            "é",
            &"x".repeat(65),
        ] {
            assert!(sanitize_map_id(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn batch_roundtrip_and_canonical_sort() -> Result<(), ProtocolError> {
        let batch = LockstepBatch {
            sender_slot: 3,
            exec_tick: 12_345_678,
            commands: vec![vec![1, 2, 3], vec![], vec![255; 32]],
        };
        let encoded = batch.encode()?;
        assert!(encoded.len() <= MAX_DATAGRAM_BYTES);
        let decoded = LockstepBatch::decode(&encoded)?;
        assert_eq!(decoded, batch);

        let mut cmds = vec![
            (2_u8, 1_u32, vec![9_u8]),
            (1_u8, 5_u32, vec![8_u8]),
            (1_u8, 2_u32, vec![7_u8]),
            (2_u8, 0_u32, vec![6_u8]),
        ];
        canonical_sort_commands(&mut cmds);
        assert_eq!(cmds[0].0, 1);
        assert_eq!(cmds[0].1, 2);
        assert_eq!(cmds[1].1, 5);
        assert_eq!(cmds[2].0, 2);
        assert_eq!(cmds[2].1, 0);
        Ok(())
    }

    #[test]
    fn canonical_sort_is_total_order_independent_of_input_order() {
        let mut a = vec![
            (1_u8, 7_u32, vec![1_u8]),
            (1_u8, 7_u32, vec![2_u8]),
            (1_u8, 7_u32, vec![]),
        ];
        let mut b = vec![
            (1_u8, 7_u32, vec![]),
            (1_u8, 7_u32, vec![2_u8]),
            (1_u8, 7_u32, vec![1_u8]),
        ];
        canonical_sort_commands(&mut a);
        canonical_sort_commands(&mut b);
        assert_eq!(a, b);
        assert_eq!(a[0].2, Vec::<u8>::new());
        assert_eq!(a[1].2, vec![1_u8]);
        assert_eq!(a[2].2, vec![2_u8]);
    }

    #[test]
    fn malformed_packets_never_panic_or_allocate_huge() {
        assert_eq!(LockstepBatch::decode(&[]), Err(ProtocolError::Truncated));
        // Valid header with count = 65535 -> TooManyCommands before allocation.
        let mut evil = vec![1_u8, 0_u8];
        evil.extend_from_slice(&1_u64.to_le_bytes());
        evil.extend_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(
            LockstepBatch::decode(&evil),
            Err(ProtocolError::TooManyCommands(65_535))
        );

        // Huge input buffer rejected upfront.
        let big = vec![0_u8; MAX_DATAGRAM_BYTES + 1];
        assert_eq!(
            LockstepBatch::decode(&big),
            Err(ProtocolError::DatagramTooLarge(MAX_DATAGRAM_BYTES + 1))
        );

        // Truncated command body and trailing bytes.
        let b = LockstepBatch {
            sender_slot: 0,
            exec_tick: 1,
            commands: vec![vec![1, 2, 3, 4]],
        };
        let enc = b.encode().expect("valid encode in test");
        assert_eq!(
            LockstepBatch::decode(&enc[..enc.len() - 1]),
            Err(ProtocolError::Truncated)
        );
        let mut extra = enc.clone();
        extra.push(0);
        assert_eq!(
            LockstepBatch::decode(&extra),
            Err(ProtocolError::TrailingBytes)
        );

        // Fuzz-style mutation sweep: never panics.
        for len in 0..MAX_DATAGRAM_BYTES {
            let mut buf = vec![0_u8; len];
            for (i, byte) in buf.iter_mut().enumerate() {
                *byte = (i.wrapping_mul(37).wrapping_add(len)) as u8;
            }
            if !buf.is_empty() {
                buf[0] = 1;
            }
            let _ = LockstepBatch::decode(&buf);
        }
    }
}
