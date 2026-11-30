/// Braille character mapping: 2×4 dot grid per character cell.
///
/// Unicode braille patterns occupy U+2800..U+28FF.  The dot-to-bit mapping is:
///
///   bit 0 → dot 1 (top-left)      bit 3 → dot 4 (top-right)
///   bit 1 → dot 2 (middle-left)   bit 4 → dot 5 (middle-right)
///   bit 2 → dot 3 (bottom-left)   bit 5 → dot 6 (bottom-right)
///   bit 6 → dot 7 (lower-left)    bit 7 → dot 8 (lower-right)
///
/// Within a character cell, coordinates (sub_x, sub_y) where sub_x ∈ {0,1}
/// and sub_y ∈ {0,1,2,3} map to dots as:
///   sub_x=0, sub_y=0 → dot 1 (bit 0)
///   sub_x=0, sub_y=1 → dot 2 (bit 1)
///   sub_x=0, sub_y=2 → dot 3 (bit 2)
///   sub_x=0, sub_y=3 → dot 7 (bit 6)
///   sub_x=1, sub_y=0 → dot 4 (bit 3)
///   sub_x=1, sub_y=1 → dot 5 (bit 4)
///   sub_x=1, sub_y=2 → dot 6 (bit 5)
///   sub_x=1, sub_y=3 → dot 8 (bit 7)
pub const SUB_COLS: usize = 2;
pub const SUB_ROWS: usize = 4;

/// Build a braille character from an 8-bit dot mask.
pub fn braille_char(mask: u8) -> char {
    char::from_u32(0x2800u32 | u32::from(mask)).unwrap_or(' ')
}

/// Set a specific dot within a character cell.
/// sub_x in 0..2, sub_y in 0..4.
pub fn dot_index(sub_x: usize, sub_y: usize) -> u8 {
    match (sub_x, sub_y) {
        (0, 0) => 0,
        (0, 1) => 1,
        (0, 2) => 2,
        (0, 3) => 6,
        (1, 0) => 3,
        (1, 1) => 4,
        (1, 2) => 5,
        (1, 3) => 7,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_index_covers_all() {
        let mut seen = [false; 8];
        for sx in 0..SUB_COLS {
            for sy in 0..SUB_ROWS {
                let idx = dot_index(sx, sy) as usize;
                seen[idx] = true;
            }
        }
        assert!(seen.iter().all(|&v| v), "all 8 dots must be covered");
    }

    #[test]
    fn braille_round_trip() {
        for mask in 0u8..=255u8 {
            let ch = braille_char(mask);
            assert!(ch as u32 >= 0x2800 && ch as u32 <= 0x28FF);
        }
    }

    #[test]
    fn empty_is_blank() {
        assert_eq!(braille_char(0), '\u{2800}');
    }

    #[test]
    fn full_mask_is_all_dots() {
        assert_eq!(braille_char(0xFF), '\u{28FF}');
    }
}
