#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub handle: u64,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopSnapshot {
    pub width: i32,
    pub height: i32,
    pub floor: Platform,
    pub windows: Vec<Platform>,
    pub work_areas: Vec<WorkArea>,
}

impl DesktopSnapshot {
    pub fn empty(width: i32, height: i32) -> Self {
        let floor = Platform {
            handle: 0,
            left: 0,
            top: height,
            right: width,
            bottom: height,
        };
        Self {
            width,
            height,
            floor,
            windows: Vec::new(),
            work_areas: vec![WorkArea {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            }],
        }
    }

    pub fn area_at(&self, x: f32, y: f32) -> WorkArea {
        if self.work_areas.is_empty() {
            return WorkArea {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.floor.top,
            };
        }
        *self
            .work_areas
            .iter()
            .min_by(|a, b| {
                let da = area_dist_sq(**a, x, y);
                let db = area_dist_sq(**b, x, y);
                da.total_cmp(&db)
            })
            .unwrap()
    }

    pub fn floor_at(&self, x: f32, y: f32) -> Platform {
        let area = self.area_at(x, y);
        Platform {
            handle: 0,
            left: area.left,
            top: area.bottom,
            right: area.right,
            bottom: area.bottom,
        }
    }

    pub fn horizontal_span(&self, x: f32, y: f32) -> (i32, i32) {
        let area = self.area_at(x, y);
        let mut left = area.left;
        let mut right = area.right;
        let yi = y.round() as i32;

        let mut sorted_desc = self.work_areas.clone();
        sorted_desc.sort_by(|a, b| b.left.cmp(&a.left));
        for wa in &sorted_desc {
            if wa.right == left && wa.top <= yi && yi <= wa.bottom {
                left = wa.left;
            }
        }

        let mut sorted_asc = self.work_areas.clone();
        sorted_asc.sort_by(|a, b| a.left.cmp(&b.left));
        for wa in &sorted_asc {
            if wa.left == right && wa.top <= yi && yi <= wa.bottom {
                right = wa.right;
            }
        }

        (left, right)
    }

    pub fn floor_neighbor(&self, floor: Platform, direction: i32) -> Option<Platform> {
        let source_top = self
            .area_at((floor.left + floor.right) as f32 / 2.0, floor.top as f32)
            .top;
        for wa in &self.work_areas {
            let adjacent = (direction > 0 && wa.left == floor.right)
                || (direction < 0 && wa.right == floor.left);
            if adjacent && wa.top.max(source_top) < floor.top.min(wa.bottom) {
                return Some(Platform {
                    handle: 0,
                    left: wa.left,
                    top: wa.bottom,
                    right: wa.right,
                    bottom: wa.bottom,
                });
            }
        }
        None
    }

    pub fn platforms(&self) -> Vec<Platform> {
        let mut list = Vec::with_capacity(self.windows.len() + self.work_areas.len().max(1));
        list.extend_from_slice(&self.windows);
        if self.work_areas.is_empty() {
            list.push(self.floor);
        } else {
            for wa in &self.work_areas {
                list.push(Platform {
                    handle: 0,
                    left: wa.left,
                    top: wa.bottom,
                    right: wa.right,
                    bottom: wa.bottom,
                });
            }
        }
        list
    }

    pub fn get(&self, handle: u64) -> Option<Platform> {
        if handle == 0 {
            return Some(self.floor);
        }
        self.windows.iter().copied().find(|p| p.handle == handle)
    }

    pub fn inside_window(&self, x: f32, y: f32) -> bool {
        let xi = x;
        let yi = y;
        self.windows.iter().any(|w| {
            w.left as f32 <= xi && xi < w.right as f32 && (w.top as f32) < yi && yi < w.bottom as f32
        })
    }

    pub fn intersects_window_sweep(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
        let (left, right) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        self.windows.iter().any(|w| {
            (w.left as f32) <= right
                && left < w.right as f32
                && (w.top as f32) < y1
                && y0 < w.bottom as f32
        })
    }
}

fn area_dist_sq(area: WorkArea, x: f32, y: f32) -> f32 {
    let dx = (area.left as f32 - x).max(x - (area.right - 1) as f32).max(0.0);
    let dy = (area.top as f32 - y).max(y - area.bottom as f32).max(0.0);
    dx * dx + dy * dy
}
