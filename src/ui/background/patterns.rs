use ratatui::{Frame, layout::Rect, style::Color};

const SEED_X_MULTIPLIER: u64 = 2_654_435_761;
const SEED_Y_MULTIPLIER: u64 = 2_246_822_519;
const HASH_MULTIPLIER: u64 = 73_244_475;
const HASH_SHIFT: u32 = 16;
const GENERATION_MULTIPLIER: u64 = 3_266_489_917;
const MATRIX_MIN_INTERVAL: u64 = 20;
const MATRIX_INTERVAL_SPREAD: u64 = 51;
const MATRIX_SHADES: u64 = 7;
const MATRIX_BASE: (u8, u8, u8) = (28, 47, 73);
const MATRIX_SYMBOLS: &[char] = &[
    'ᚠ', 'ᚢ', 'ᚦ', 'ᚨ', 'ᚱ', 'ᚷ', 'ᚹ', 'ᚺ', 'ᚾ', 'ᛁ', 'ᛃ', 'ᛇ', 'ᛈ', 'ᛉ', 'ᛋ', 'ᛏ', 'ᛒ', 'ᛖ', 'ᛗ',
    'ᛚ', 'ᛜ', 'ᛞ', 'ᛟ', '∷', '⋮', '∴', '⌁',
];
const STAR_SPARSITY: u64 = 37;
const STAR_MIN_INTERVAL: u64 = 6;
const STAR_INTERVAL_SPREAD: u64 = 11;
const STAR_SYMBOLS: [char; 3] = ['·', '+', '✦'];
const STAR_COLORS: [Color; 4] = [
    Color::Rgb(22, 38, 59),
    Color::Rgb(35, 59, 87),
    Color::Rgb(55, 88, 119),
    Color::Rgb(35, 59, 87),
];
const CIRCUIT_COLUMNS: u16 = 14;
const CIRCUIT_ROWS: u16 = 6;
const CIRCUIT_PULSE_SECONDS: u64 = 3;
const CIRCUIT_TRACE_COLOR: Color = Color::Rgb(18, 39, 61);
const CIRCUIT_NODE_COLOR: Color = Color::Rgb(35, 65, 92);
const CIRCUIT_PULSE_COLOR: Color = Color::Rgb(58, 102, 138);
const CIRCUIT_HORIZONTAL: char = '─';
const CIRCUIT_VERTICAL: char = '│';
const CIRCUIT_NODE: char = '◇';
const CIRCUIT_PULSE: char = '●';

pub(super) fn seed(x: u16, y: u16) -> u64 {
    let seed =
        u64::from(x).wrapping_mul(SEED_X_MULTIPLIER) ^ u64::from(y).wrapping_mul(SEED_Y_MULTIPLIER);

    (seed ^ (seed >> HASH_SHIFT)).wrapping_mul(HASH_MULTIPLIER)
}

pub(super) fn matrix(frame: &mut Frame, area: Rect, tick: u64) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let seed = seed(x, y - area.y);
            let interval = MATRIX_MIN_INTERVAL + seed % MATRIX_INTERVAL_SPREAD;
            let generation = tick.wrapping_add(seed % interval) / interval;
            let sample = seed ^ generation.wrapping_mul(GENERATION_MULTIPLIER);
            let mixed = (sample ^ (sample >> HASH_SHIFT)).wrapping_mul(HASH_MULTIPLIER);
            let symbol = MATRIX_SYMBOLS
                [((mixed ^ (mixed >> HASH_SHIFT)) % MATRIX_SYMBOLS.len() as u64) as usize];
            let shade = (seed % MATRIX_SHADES) as u8;
            let (red, green, blue) = MATRIX_BASE;

            frame.buffer_mut()[(x, y)]
                .set_char(symbol)
                .set_fg(Color::Rgb(red + shade, green + shade, blue + shade));
        }
    }
}

pub(super) fn stars(frame: &mut Frame, area: Rect, tick: u64) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let seed = seed(x - area.x, y - area.y);

            if !seed.is_multiple_of(STAR_SPARSITY) {
                continue;
            }

            let interval = STAR_MIN_INTERVAL + seed % STAR_INTERVAL_SPREAD;
            let phase = tick.wrapping_add(seed % interval) / interval;
            let color = STAR_COLORS[(seed.wrapping_add(phase) % STAR_COLORS.len() as u64) as usize];
            let symbol = STAR_SYMBOLS[(seed % STAR_SYMBOLS.len() as u64) as usize];
            frame.buffer_mut()[(x, y)].set_char(symbol).set_fg(color);
        }
    }
}

pub(super) fn circuit(frame: &mut Frame, area: Rect, tick: u64) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let column = (x - area.x) % CIRCUIT_COLUMNS;
            let row = (y - area.y) % CIRCUIT_ROWS;
            let horizontal = row == CIRCUIT_ROWS / 2;
            let vertical = column == CIRCUIT_COLUMNS / 2;

            if !horizontal && !vertical {
                continue;
            }

            let block = seed((x - area.x) / CIRCUIT_COLUMNS, (y - area.y) / CIRCUIT_ROWS);
            let pulse =
                (tick / CIRCUIT_PULSE_SECONDS).wrapping_add(block) % u64::from(CIRCUIT_COLUMNS);
            let (symbol, color) = if horizontal && vertical {
                (CIRCUIT_NODE, CIRCUIT_NODE_COLOR)
            } else if horizontal && u64::from(column) == pulse {
                (CIRCUIT_PULSE, CIRCUIT_PULSE_COLOR)
            } else if horizontal {
                (CIRCUIT_HORIZONTAL, CIRCUIT_TRACE_COLOR)
            } else {
                (CIRCUIT_VERTICAL, CIRCUIT_TRACE_COLOR)
            };

            frame.buffer_mut()[(x, y)].set_char(symbol).set_fg(color);
        }
    }
}
