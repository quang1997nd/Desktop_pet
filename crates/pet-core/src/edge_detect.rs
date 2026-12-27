pub const DEFAULT_EDGE_THRESHOLD: u8 = 28;
pub const MIN_EDGE_COVERAGE: f32 = 0.65;

#[derive(Debug, Clone, Copy)]
pub struct StripCaptureRequest {
    pub pet_id: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub scan_depth: u32,
    pub threshold: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct StripCaptureResult {
    pub pet_id: u64,
    pub req_y: f32,
    pub edge_y: Option<i32>,
}

/// Detect the first horizontal edge in a top-down BGRA pixel strip.
/// Mirrors `surface_scanner.py::find_ledge_under_pet` with zero allocations.
pub fn find_ledge_in_bgra(
    bgra: &[u8],
    width: usize,
    height: usize,
    top: i32,
    threshold: u8,
) -> Option<i32> {
    if width == 0 || height < 2 || bgra.len() < width * height * 4 {
        return None;
    }
    let stride = width * 4;
    let min_hits = ((width as f32) * MIN_EDGE_COVERAGE).ceil() as usize;

    for row in 0..(height - 1) {
        let r0 = &bgra[row * stride..(row + 1) * stride];
        let r1 = &bgra[(row + 1) * stride..(row + 2) * stride];
        let mut hits = 0usize;
        for col in 0..width {
            let i = col * 4;
            let db = (r1[i] as i16 - r0[i] as i16).unsigned_abs() as u8;
            let dg = (r1[i + 1] as i16 - r0[i + 1] as i16).unsigned_abs() as u8;
            let dr = (r1[i + 2] as i16 - r0[i + 2] as i16).unsigned_abs() as u8;
            if db.max(dg).max(dr) > threshold {
                hits += 1;
            }
        }
        if hits >= min_hits {
            return Some(top + row as i32 + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sharp_horizontal_edge() {
        let w = 20;
        let h = 10;
        let mut buf = vec![30u8; w * h * 4];
        // Rows 4..10 have bright white pixels -> edge between row 3 and 4
        for row in 4..h {
            for col in 0..w {
                let i = (row * w + col) * 4;
                buf[i] = 200;
                buf[i + 1] = 200;
                buf[i + 2] = 200;
                buf[i + 3] = 255;
            }
        }
        let edge = find_ledge_in_bgra(&buf, w, h, 100, DEFAULT_EDGE_THRESHOLD);
        assert_eq!(edge, Some(104));
    }

    #[test]
    fn rejects_low_coverage_and_below_threshold() {
        let w = 20;
        let h = 6;
        let mut buf = vec![50u8; w * h * 4];
        // Only half the columns change (50% < 65%)
        for row in 2..h {
            for col in 0..10 {
                let i = (row * w + col) * 4;
                buf[i] = 200;
                buf[i + 1] = 200;
                buf[i + 2] = 200;
            }
        }
        assert_eq!(find_ledge_in_bgra(&buf, w, h, 0, DEFAULT_EDGE_THRESHOLD), None);

        // Full row changes by 20 <= threshold 28
        let mut subtle = vec![50u8; w * h * 4];
        for row in 2..h {
            for col in 0..w {
                let i = (row * w + col) * 4;
                subtle[i] = 70;
                subtle[i + 1] = 70;
                subtle[i + 2] = 70;
            }
        }
        assert_eq!(find_ledge_in_bgra(&subtle, w, h, 0, DEFAULT_EDGE_THRESHOLD), None);
    }
}
