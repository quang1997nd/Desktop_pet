use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use pet_core::edge_detect::{StripCaptureRequest, StripCaptureResult, find_ledge_in_bgra};
use pet_platform::SurfaceCapturer;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

pub struct WinStripCapturer {
    tx: Sender<StripCaptureRequest>,
    rx: Receiver<StripCaptureResult>,
}

impl WinStripCapturer {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<StripCaptureRequest>();
        let (res_tx, res_rx) = mpsc::channel::<StripCaptureResult>();
        thread::Builder::new()
            .name("strip-capturer".into())
            .spawn(move || capture_worker(req_rx, res_tx))
            .expect("spawn strip-capturer thread");
        Self {
            tx: req_tx,
            rx: res_rx,
        }
    }
}

impl Default for WinStripCapturer {
    fn default() -> Self {
        Self::new()
    }
}

impl SurfaceCapturer for WinStripCapturer {
    fn request_strip(&self, req: StripCaptureRequest) {
        let _ = self.tx.send(req);
    }

    fn poll_results(&self) -> Vec<StripCaptureResult> {
        let mut out = Vec::new();
        while let Ok(res) = self.rx.try_recv() {
            out.push(res);
        }
        out
    }
}

struct DibScratch {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibScratch {
    unsafe fn new() -> Option<Self> {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return None;
        }
        Some(Self {
            screen_dc,
            mem_dc,
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        })
    }

    unsafe fn ensure_size(&mut self, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        if !self.bitmap.is_invalid() && self.width >= w && self.height >= h {
            return true;
        }
        if !self.bitmap.is_invalid() {
            let _ = DeleteObject(self.bitmap);
            self.bitmap = HBITMAP::default();
        }
        let alloc_w = w.max(512);
        let alloc_h = h.max(128);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: alloc_w,
                biHeight: -alloc_h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            return false;
        };
        if bmp.is_invalid() || bits.is_null() {
            return false;
        }
        SelectObject(self.mem_dc, bmp);
        self.bitmap = bmp;
        self.bits = bits as *mut u8;
        self.width = alloc_w;
        self.height = alloc_h;
        true
    }

    unsafe fn capture_strip(&mut self, req: &StripCaptureRequest) -> Option<i32> {
        if req.width <= 0.0 || req.scan_depth < 2 {
            return None;
        }
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        let first_col = (req.x - req.width * 0.5).floor() as i32;
        let left = first_col.max(vx);
        let right = (first_col + req.width.ceil() as i32).min(vx + vw);
        let first_row = req.y.ceil() as i32 + 1;
        let top = first_row.max(vy);
        let bottom = (first_row + req.scan_depth as i32).min(vy + vh);

        let w = right - left;
        let h = bottom - top;
        if w <= 0 || h < 2 {
            return None;
        }
        if !self.ensure_size(w, h) {
            return None;
        }
        if BitBlt(
            self.mem_dc,
            0,
            0,
            w,
            h,
            self.screen_dc,
            left,
            top,
            SRCCOPY,
        )
        .is_err()
        {
            return None;
        }

        // Copy packed rows from DIB stride (self.width) into contiguous slice for edge detector.
        let stride = (self.width * 4) as usize;
        let row_bytes = (w * 4) as usize;
        let mut packed = vec![0u8; row_bytes * h as usize];
        let src = std::slice::from_raw_parts(self.bits, stride * h as usize);
        for row in 0..h as usize {
            packed[row * row_bytes..(row + 1) * row_bytes]
                .copy_from_slice(&src[row * stride..row * stride + row_bytes]);
        }
        find_ledge_in_bgra(&packed, w as usize, h as usize, top, req.threshold)
    }
}

impl Drop for DibScratch {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.is_invalid() {
                ReleaseDC(None, self.screen_dc);
            }
        }
    }
}

fn capture_worker(req_rx: Receiver<StripCaptureRequest>, res_tx: Sender<StripCaptureResult>) {
    let mut scratch = unsafe { DibScratch::new() };
    while let Ok(first) = req_rx.recv() {
        let mut latest_by_pet: HashMap<u64, StripCaptureRequest> = HashMap::new();
        latest_by_pet.insert(first.pet_id, first);
        while let Ok(more) = req_rx.try_recv() {
            latest_by_pet.insert(more.pet_id, more);
        }
        for (_, req) in latest_by_pet {
            let edge_y = scratch
                .as_mut()
                .and_then(|s| unsafe { s.capture_strip(&req) });
            if res_tx
                .send(StripCaptureResult {
                    pet_id: req.pet_id,
                    req_y: req.y,
                    edge_y,
                })
                .is_err()
            {
                return;
            }
        }
    }
}
