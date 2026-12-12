//! The pictures that show unread messages: a dot on the tray icon and the number on the taskbar button (Windows'
//! overlay icon). Plain RGBA, row by row, four bytes a pixel.

/// The overlay's size; Windows scales it to the taskbar's (16 px at 100 %).
pub const BADGE_SIZE: u32 = 32;

/// The unread dot's and badge's red.
pub const RED: [u8; 3] = [0xe5, 0x48, 0x4d];

/// `icon` (`width` x `height` RGBA) with a dot of `color` in its top right corner and a see-through gap around it,
/// so it stands out on any taskbar.
pub fn with_dot(icon: &[u8], width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
    let mut out = icon.to_vec();
    let size = width.min(height) as f32;
    let radius = (size * 0.22).max(3.0);
    let gap = (size * 0.06).max(1.0);
    let (cx, cy) = (width as f32 - radius - 0.5, radius + 0.5);
    for y in 0..height {
        for x in 0..width {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * width + x) * 4) as usize;
            let Some(px) = out.get_mut(i..i + 4) else { continue };
            // The gap: what's under it fades out.
            let cut = (radius + gap + 0.5 - d).clamp(0.0, 1.0);
            px[3] = (f32::from(px[3]) * (1.0 - cut)).round() as u8;
            let cover = (radius + 0.5 - d).clamp(0.0, 1.0);
            if cover > 0.0 {
                blend(px, color, cover);
            }
        }
    }
    out
}

/// The text a count shows: up to 99, then "99+".
pub fn count_label(count: u64) -> String {
    if count > 99 { "99+".to_owned() } else { count.to_string() }
}

/// The taskbar's badge for `count` unread: a red circle with the number in white, [`BADGE_SIZE`] square. `None` for
/// nothing unread.
pub fn count_badge(count: u64) -> Option<Vec<u8>> {
    if count == 0 {
        return None;
    }
    let size = BADGE_SIZE;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let radius = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - radius).powi(2) + (y as f32 + 0.5 - radius).powi(2)).sqrt();
            let cover = (radius - d).clamp(0.0, 1.0);
            if cover > 0.0 {
                let i = ((y * size + x) * 4) as usize;
                blend(&mut out[i..i + 4], RED, cover);
            }
        }
    }
    let label = count_label(count);
    let glyphs: Vec<&[u8; 5]> = label.chars().filter_map(glyph).collect();
    let n = glyphs.len() as u32;
    // The biggest scale whose text fits inside the circle.
    let scale = [4u32, 3, 2, 1].into_iter().find(|s| n * 3 * s + (n - 1) * s <= 22).unwrap_or(1);
    let (text_width, text_height) = (n * 3 * scale + (n - 1) * scale, 5 * scale);
    let (x0, y0) = ((size - text_width) / 2, (size - text_height) / 2);
    for (g, rows) in glyphs.iter().enumerate() {
        let gx = x0 + g as u32 * 4 * scale;
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3u32 {
                if bits & (0b100 >> col) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let (x, y) = (gx + col * scale + dx, y0 + row as u32 * scale + dy);
                        let i = ((y * size + x) * 4) as usize;
                        out[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    Some(out)
}

/// Lays `color` over `px` (RGBA, straight alpha) with `cover` (0 to 1) opacity.
fn blend(px: &mut [u8], color: [u8; 3], cover: f32) {
    let under = f32::from(px[3]) / 255.0;
    let alpha = cover + under * (1.0 - cover);
    for c in 0..3 {
        let mixed = (f32::from(color[c]) * cover + f32::from(px[c]) * under * (1.0 - cover)) / alpha.max(f32::EPSILON);
        px[c] = mixed.round().clamp(0.0, 255.0) as u8;
    }
    px[3] = (alpha * 255.0).round() as u8;
}

/// A 3 x 5 pixel glyph: five rows, the low three bits of each from left to right.
fn glyph(c: char) -> Option<&'static [u8; 5]> {
    const DIGITS: [[u8; 5]; 10] = [
        [0b111, 0b101, 0b101, 0b101, 0b111],
        [0b010, 0b110, 0b010, 0b010, 0b111],
        [0b111, 0b001, 0b111, 0b100, 0b111],
        [0b111, 0b001, 0b111, 0b001, 0b111],
        [0b101, 0b101, 0b111, 0b001, 0b001],
        [0b111, 0b100, 0b111, 0b001, 0b111],
        [0b111, 0b100, 0b111, 0b101, 0b111],
        [0b111, 0b001, 0b001, 0b001, 0b001],
        [0b111, 0b101, 0b111, 0b101, 0b111],
        [0b111, 0b101, 0b111, 0b001, 0b111],
    ];
    const PLUS: [u8; 5] = [0b000, 0b010, 0b111, 0b010, 0b000];
    match c {
        '+' => Some(&PLUS),
        c => c.to_digit(10).map(|d| &DIGITS[d as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(image: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        image[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn the_dot_goes_top_right_with_a_gap_and_leaves_the_rest() {
        let icon = vec![10u8; 32 * 32 * 4].chunks(4).flat_map(|_| [10, 20, 30, 255]).collect::<Vec<_>>();
        let dotted = with_dot(&icon, 32, 32, RED);
        assert_eq!(px(&dotted, 32, 27, 4), [RED[0], RED[1], RED[2], 255]);
        assert_eq!(px(&dotted, 32, 2, 30), [10, 20, 30, 255]);
        // Just outside the dot, the icon is cut away.
        let radius = 32.0 * 0.22;
        let gap_x = (32.0 - radius - 0.5 - radius - 1.0) as u32;
        assert!(px(&dotted, 32, gap_x, 7)[3] < 255);
        assert_eq!(dotted.len(), icon.len());
    }

    #[test]
    fn counts_show_up_to_99() {
        assert_eq!(count_label(7), "7");
        assert_eq!(count_label(99), "99");
        assert_eq!(count_label(100), "99+");
    }

    #[test]
    fn the_badge_is_a_red_circle_with_a_white_number() {
        assert!(count_badge(0).is_none());
        let badge = count_badge(8).unwrap();
        assert_eq!(badge.len(), (BADGE_SIZE * BADGE_SIZE * 4) as usize);
        // Corners are see-through, the edge red, the 8's top bar white.
        assert_eq!(px(&badge, BADGE_SIZE, 0, 0)[3], 0);
        assert_eq!(px(&badge, BADGE_SIZE, 3, 16), [RED[0], RED[1], RED[2], 255]);
        assert_eq!(px(&badge, BADGE_SIZE, 16, 7), [255, 255, 255, 255]);
        // Three glyphs still fit.
        assert!(count_badge(1234).is_some());
    }
}
