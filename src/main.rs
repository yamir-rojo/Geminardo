#![windows_subsystem = "windows"]

mod usage;
mod win32;

use core::cell::UnsafeCell;
use core::fmt::Write as _;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use usage::{fetch_gemini_quota, format_countdown, QuotaSnapshot, StackBuf};
use win32::*;

// Client area dimensions (compact borderless rounded widget, balanced padding)
const CLIENT_W: i32 = 416;
const CLIENT_H: i32 = 242;
const TITLEBAR_H: i32 = 34;

const TIMER_POLL_ID: usize = 1;
const TIMER_POLL_MS: u32 = 5_000; // Auto-refresh quota every 5s (0 tokens)
const TIMER_UI_ID: usize = 2;
const TIMER_UI_MS: u32 = 5_000;
const TRAY_ID: UINT = 1;

const ID_MENU_SHOW: usize = 1001;
const ID_MENU_HIDE: usize = 1002;
const ID_MENU_REFRESH: usize = 1003;
const ID_MENU_EXIT: usize = 1004;
const ID_MENU_LANG_ES: usize = 2001;
const ID_MENU_LANG_EN: usize = 2002;
const ID_MENU_SKIN_COTTAGE: usize = 2011;
const ID_MENU_SKIN_XP: usize = 2012;
const ID_MENU_AUTOSTART: usize = 2020;

// Clickable mushroom hitbox inside titlebar
const MUSH_L: i32 = 8;
const MUSH_T: i32 = 4;
const MUSH_R: i32 = 34;
const MUSH_B: i32 = 30;

// Custom buttons in titlebar: [_] [×]
const BTN_CLOSE_R: i32 = CLIENT_W - 10;
const BTN_CLOSE_L: i32 = BTN_CLOSE_R - 22;
const BTN_MIN_R: i32 = BTN_CLOSE_L - 5;
const BTN_MIN_L: i32 = BTN_MIN_R - 22;
const BTN_T: i32 = 7;
const BTN_B: i32 = 27;

// --- Cottagecore Palette ---
const COL_GINGHAM_A: COLORREF = rgb(246, 239, 226);
const COL_GINGHAM_B: COLORREF = rgb(235, 225, 206);
const COL_GINGHAM_C: COLORREF = rgb(225, 212, 189);
const COL_SHADOW: COLORREF = rgb(186, 173, 148);
const COL_PAPER: COLORREF = rgb(255, 251, 242);
const COL_BORDER_MOSS: COLORREF = rgb(107, 123, 91);
const COL_BORDER_SOFT: COLORREF = rgb(198, 185, 159);
const COL_WHITE: COLORREF = rgb(255, 255, 255);
const COL_TITLE_BG: COLORREF = rgb(182, 196, 162);
const COL_TITLE_HI: COLORREF = rgb(212, 223, 196);
const COL_TITLE_TXT: COLORREF = rgb(58, 70, 46);
const COL_INK: COLORREF = rgb(74, 63, 53);
const COL_MUTED: COLORREF = rgb(130, 118, 102);
const COL_STITCH: COLORREF = rgb(196, 180, 154);
const COL_TRACK: COLORREF = rgb(233, 224, 206);
const COL_SAGE: COLORREF = rgb(125, 160, 126);
const COL_SAGE_HI: COLORREF = rgb(168, 200, 168);
const COL_SAGE_EDGE: COLORREF = rgb(88, 118, 89);
const COL_ROSE: COLORREF = rgb(214, 145, 136);
const COL_ROSE_HI: COLORREF = rgb(237, 184, 177);
const COL_ROSE_EDGE: COLORREF = rgb(166, 98, 90);
const COL_HONEY: COLORREF = rgb(223, 180, 104);
const COL_HONEY_HI: COLORREF = rgb(242, 211, 150);
const COL_HONEY_EDGE: COLORREF = rgb(168, 125, 56);
const COL_BERRY: COLORREF = rgb(201, 102, 95);
const COL_BERRY_HI: COLORREF = rgb(227, 143, 136);
const COL_BERRY_EDGE: COLORREF = rgb(148, 66, 60);
const COL_MUSH_RED: COLORREF = rgb(204, 104, 92);
const COL_MUSH_STEM: COLORREF = rgb(245, 235, 216);
const COL_DAISY_PETAL: COLORREF = rgb(252, 246, 232);
const COL_DAISY_CENTER: COLORREF = rgb(229, 182, 96);

// --- Windows XP Luna Blue Palette ---
const XP_TITLE_MAIN: COLORREF = rgb(0, 84, 227);     // #0054E3 classic XP blue
const XP_TITLE_TOP: COLORREF = rgb(61, 149, 255);    // #3D95FF glossy top strip
const XP_TITLE_BOT: COLORREF = rgb(0, 60, 165);      // #003CA5 lower bevel
const XP_BORDER: COLORREF = rgb(0, 60, 116);         // #003C74 window frame
const XP_BODY_BG: COLORREF = rgb(236, 233, 216);     // #ECE9D8 Luna beige
const XP_PANEL_BG: COLORREF = rgb(255, 255, 255);    // #FFFFFF inset card
const XP_PANEL_EDGE: COLORREF = rgb(208, 205, 190);  // #D0CDBE group border
const XP_INK: COLORREF = rgb(0, 0, 0);
const XP_MUTED: COLORREF = rgb(90, 90, 90);
const XP_TRACK: COLORREF = rgb(255, 255, 255);
const XP_TRACK_EDGE: COLORREF = rgb(104, 104, 104);
const XP_GREEN: COLORREF = rgb(44, 186, 38);         // #2CBA26 XP progress green
const XP_GREEN_HI: COLORREF = rgb(134, 232, 114);    // #86E872 glossy highlight
const XP_GREEN_EDGE: COLORREF = rgb(24, 126, 22);    // #187E16 block border
const XP_MIN_BG: COLORREF = rgb(46, 118, 232);
const XP_MIN_HI: COLORREF = rgb(116, 168, 252);
const XP_CLOSE_BG: COLORREF = rgb(224, 78, 62);
const XP_CLOSE_HI: COLORREF = rgb(244, 142, 130);

struct UiCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for UiCell<T> {}

static SNAP: UiCell<QuotaSnapshot> = UiCell(UnsafeCell::new(QuotaSnapshot::new()));
static IS_VISIBLE: AtomicBool = AtomicBool::new(true);
static FETCHING: AtomicBool = AtomicBool::new(false);
static LANG_EN: AtomicBool = AtomicBool::new(false); // false = ES, true = EN
static SKIN_XP: AtomicBool = AtomicBool::new(false); // false = Cottagecore, true = Windows XP
static HOVER_MUSH: AtomicBool = AtomicBool::new(false);
static MAIN_HWND_RAW: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn worker_fetch(_param: *mut core::ffi::c_void) -> DWORD {
    let snap = fetch_gemini_quota();
    let boxed = Box::into_raw(Box::new(snap));
    let hwnd = MAIN_HWND_RAW.load(Ordering::Relaxed) as HWND;
    if !hwnd.is_null() {
        PostMessageW(hwnd, WM_QUOTA_UPDATED, 0, boxed as LPARAM);
    } else {
        drop(Box::from_raw(boxed));
    }
    0
}

fn spawn_fetch(hwnd: HWND) {
    if FETCHING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    unsafe {
        let s = &mut *SNAP.0.get();
        s.loading = true;
        let th = CreateThread(ptr::null(), 0, Some(worker_fetch), ptr::null_mut(), 0, ptr::null_mut());
        if !th.is_null() {
            CloseHandle(th);
        } else {
            FETCHING.store(false, Ordering::SeqCst);
            s.loading = false;
        }
    }
}

fn fill_rgb(hdc: HDC, l: i32, t: i32, r: i32, b: i32, col: COLORREF) {
    unsafe {
        let br = CreateSolidBrush(col);
        let rc = RECT { left: l, top: t, right: r, bottom: b };
        FillRect(hdc, &rc, br);
        DeleteObject(br);
    }
}

fn frame_rgb(hdc: HDC, l: i32, t: i32, r: i32, b: i32, col: COLORREF) {
    unsafe {
        let br = CreateSolidBrush(col);
        let rc = RECT { left: l, top: t, right: r, bottom: b };
        FrameRect(hdc, &rc, br);
        DeleteObject(br);
    }
}

fn draw_text(hdc: HDC, text: &str, mut rc: RECT, color: COLORREF, flags: UINT) {
    let mut wide = [0u16; 128];
    let n = to_wide_null(text, &mut wide);
    unsafe {
        SetTextColor(hdc, color);
        DrawTextW(hdc, wide.as_ptr(), n as i32, &mut rc, flags);
    }
}

fn create_font(height: i32, weight: i32, italic: bool, name: &str) -> HFONT {
    let mut face = [0u16; 32];
    to_wide_null(name, &mut face);
    unsafe {
        CreateFontW(
            height, 0, 0, 0, weight,
            if italic { 1 } else { 0 },
            0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr(),
        )
    }
}

fn draw_gingham_bg(hdc: HDC, w: i32, h: i32) {
    fill_rgb(hdc, 0, 0, w, h, COL_GINGHAM_A);
    let tile = 14;
    let mut y = 0;
    let mut row = 0;
    while y < h {
        let mut x = 0;
        let mut col = 0;
        while x < w {
            let odd_r = (row & 1) == 1;
            let odd_c = (col & 1) == 1;
            if odd_r && odd_c {
                fill_rgb(hdc, x, y, x + tile, y + tile, COL_GINGHAM_C);
            } else if odd_r || odd_c {
                fill_rgb(hdc, x, y, x + tile, y + tile, COL_GINGHAM_B);
            }
            x += tile;
            col += 1;
        }
        y += tile;
        row += 1;
    }
}

fn draw_pixel_mushroom(hdc: HDC, x: i32, y: i32, outline: COLORREF) {
    fill_rgb(hdc, x + 5, y + 7, x + 9, y + 12, COL_MUSH_STEM);
    fill_rgb(hdc, x + 4, y + 11, x + 10, y + 12, COL_MUSH_STEM);
    fill_rgb(hdc, x + 4, y + 7, x + 5, y + 12, outline);
    fill_rgb(hdc, x + 9, y + 7, x + 10, y + 12, outline);
    fill_rgb(hdc, x + 4, y + 12, x + 10, y + 13, outline);
    fill_rgb(hdc, x + 2, y + 3, x + 12, y + 7, COL_MUSH_RED);
    fill_rgb(hdc, x + 4, y + 1, x + 10, y + 3, COL_MUSH_RED);
    fill_rgb(hdc, x + 4, y + 3, x + 6, y + 5, COL_PAPER);
    fill_rgb(hdc, x + 8, y + 4, x + 10, y + 6, COL_PAPER);
    fill_rgb(hdc, x + 6, y + 1, x + 8, y + 2, COL_PAPER);
    fill_rgb(hdc, x + 1, y + 7, x + 13, y + 8, outline);
    fill_rgb(hdc, x + 1, y + 3, x + 2, y + 7, outline);
    fill_rgb(hdc, x + 12, y + 3, x + 13, y + 7, outline);
    fill_rgb(hdc, x + 3, y + 1, x + 4, y + 3, outline);
    fill_rgb(hdc, x + 10, y + 1, x + 11, y + 3, outline);
    fill_rgb(hdc, x + 4, y, x + 10, y + 1, outline);
}

fn draw_daisy(hdc: HDC, cx: i32, cy: i32) {
    fill_rgb(hdc, cx - 1, cy - 4, cx + 2, cy - 1, COL_DAISY_PETAL);
    fill_rgb(hdc, cx - 1, cy + 2, cx + 2, cy + 5, COL_DAISY_PETAL);
    fill_rgb(hdc, cx - 4, cy - 1, cx - 1, cy + 2, COL_DAISY_PETAL);
    fill_rgb(hdc, cx + 2, cy - 1, cx + 5, cy + 2, COL_DAISY_PETAL);
    fill_rgb(hdc, cx - 1, cy - 1, cx + 2, cy + 2, COL_DAISY_CENTER);
}

fn draw_sparkle(hdc: HDC, cx: i32, cy: i32, col: COLORREF) {
    fill_rgb(hdc, cx, cy - 4, cx + 1, cy + 5, col);
    fill_rgb(hdc, cx - 4, cy, cx + 5, cy + 1, col);
    fill_rgb(hdc, cx - 1, cy - 1, cx + 2, cy + 2, col);
}

fn draw_segmented_bar(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    pct: f32,
    xp: bool,
    fill_col: COLORREF,
    hi_col: COLORREF,
    edge_col: COLORREF,
) {
    if xp {
        fill_rgb(hdc, left, top, right, bottom, XP_TRACK);
        frame_rgb(hdc, left, top, right, bottom, XP_TRACK_EDGE);
        fill_rgb(hdc, left + 1, top + 1, right - 1, top + 2, rgb(210, 210, 210));
    } else {
        fill_rgb(hdc, left, top, right, bottom, COL_TRACK);
        fill_rgb(hdc, left, top, right, top + 1, COL_BORDER_SOFT);
        fill_rgb(hdc, left, top, left + 1, bottom, COL_BORDER_SOFT);
        fill_rgb(hdc, left, bottom - 1, right, bottom, COL_WHITE);
        fill_rgb(hdc, right - 1, top, right, bottom, COL_WHITE);
    }

    let segments = 20;
    let inner_l = left + 4;
    let inner_t = top + 4;
    let inner_r = right - 4;
    let inner_b = bottom - 4;
    let total_w = inner_r - inner_l;
    let gap = 2;
    let seg_w = (total_w - gap * (segments - 1)) / segments;
    let used_w = seg_w * segments + gap * (segments - 1);
    let start_x = inner_l + (total_w - used_w) / 2;
    let exact_filled = (pct / 100.0) * (segments as f32);
    let full_segs = if pct > 0.5 {
        ((exact_filled + 0.35) as i32).max(1).min(segments)
    } else {
        0
    };

    for i in 0..segments {
        let sx = start_x + i * (seg_w + gap);
        let ex = sx + seg_w;
        if i < full_segs {
            fill_rgb(hdc, sx, inner_t, ex, inner_b, fill_col);
            fill_rgb(hdc, sx + 1, inner_t + 1, ex - 1, inner_t + 3, hi_col);
            frame_rgb(hdc, sx, inner_t, ex, inner_b, edge_col);
        } else if !xp {
            fill_rgb(hdc, sx, inner_t, ex, inner_b, rgb(224, 214, 194));
            frame_rgb(hdc, sx, inner_t, ex, inner_b, rgb(206, 194, 172));
        }
    }
}

fn bar_palette(
    pct: f32,
    xp: bool,
    default_fill: COLORREF,
    default_hi: COLORREF,
    default_edge: COLORREF,
) -> (COLORREF, COLORREF, COLORREF) {
    if pct < 15.0 {
        (COL_BERRY, COL_BERRY_HI, COL_BERRY_EDGE)
    } else if pct < 40.0 {
        (COL_HONEY, COL_HONEY_HI, COL_HONEY_EDGE)
    } else if xp {
        (XP_GREEN, XP_GREEN_HI, XP_GREEN_EDGE)
    } else {
        (default_fill, default_hi, default_edge)
    }
}

fn draw_quota_section(
    hdc: HDC,
    left: i32,
    right: i32,
    top: i32,
    title: &str,
    pct: f32,
    reset_unix: i64,
    has_data: bool,
    english: bool,
    xp: bool,
    def_fill: COLORREF,
    def_hi: COLORREF,
    def_edge: COLORREF,
    font_label: HFONT,
    font_pct: HFONT,
    font_mono: HFONT,
) {
    let ink = if xp { XP_INK } else { COL_INK };
    let muted = if xp { XP_MUTED } else { COL_MUTED };

    unsafe { SelectObject(hdc, font_label); }
    draw_text(
        hdc,
        title,
        RECT { left, top, right: left + 190, bottom: top + 22 },
        ink,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    let mut pct_buf = StackBuf::<32>::new();
    if has_data {
        let tenths = ((pct * 10.0) + 0.5) as i32;
        let _ = write!(pct_buf, "{}.{}%", tenths / 10, tenths % 10);
    } else {
        let _ = write!(pct_buf, "--.-%");
    }
    let (fc, hc, ec) = bar_palette(pct, xp, def_fill, def_hi, def_edge);
    unsafe { SelectObject(hdc, font_pct); }
    draw_text(
        hdc,
        pct_buf.as_str(),
        RECT { left: right - 120, top: top - 2, right, bottom: top + 24 },
        if has_data && pct < 15.0 { COL_BERRY_EDGE } else { ink },
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );

    let bar_top = top + 26;
    let bar_bot = bar_top + 24;
    draw_segmented_bar(hdc, left, bar_top, right, bar_bot, if has_data { pct } else { 0.0 }, xp, fc, hc, ec);

    // Only the reset countdown on the right (no "en buen nivel" clutter!)
    if has_data {
        unsafe { SelectObject(hdc, font_mono); }
        let mut rst_buf = StackBuf::<48>::new();
        format_countdown(reset_unix, english, &mut rst_buf);
        draw_text(
            hdc,
            rst_buf.as_str(),
            RECT { left: right - 220, top: bar_bot + 4, right, bottom: bar_bot + 20 },
            muted,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }
}

fn paint_ui(hwnd: HWND, hdc_screen: HDC) {
    let mut rc = RECT { left: 0, top: 0, right: CLIENT_W, bottom: CLIENT_H };
    unsafe { GetClientRect(hwnd, &mut rc); }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;

    let english = LANG_EN.load(Ordering::Relaxed);
    let xp = SKIN_XP.load(Ordering::Relaxed);

    let hdc = unsafe { CreateCompatibleDC(hdc_screen) };
    let bmp = unsafe { CreateCompatibleBitmap(hdc_screen, w, h) };
    let old_bmp = unsafe { SelectObject(hdc, bmp) };

    unsafe { SetBkMode(hdc, TRANSPARENT); }

    let tb_b = TITLEBAR_H;
    let (font_title, font_sub, font_label, font_pct, font_mono) = if xp {
        (
            create_font(-14, FW_BOLD, false, "Tahoma"),
            create_font(-10, FW_NORMAL, false, "Tahoma"),
            create_font(-13, FW_BOLD, false, "Tahoma"),
            create_font(-16, FW_BOLD, false, "Tahoma"),
            create_font(-11, FW_NORMAL, false, "Tahoma"),
        )
    } else {
        (
            create_font(-15, FW_BOLD, true, "Georgia"),
            create_font(-10, FW_NORMAL, false, "Consolas"),
            create_font(-14, FW_BOLD, false, "Georgia"),
            create_font(-17, FW_BOLD, false, "Consolas"),
            create_font(-11, FW_NORMAL, false, "Consolas"),
        )
    };

    // 1. Outer background
    if xp {
        fill_rgb(hdc, 0, 0, w, h, XP_BODY_BG);
        fill_rgb(hdc, 0, 0, w, tb_b, XP_TITLE_MAIN);
        fill_rgb(hdc, 0, 0, w, 4, XP_TITLE_TOP);
        fill_rgb(hdc, 0, tb_b - 2, w, tb_b, XP_TITLE_BOT);
    } else {
        draw_gingham_bg(hdc, w, h);
        fill_rgb(hdc, 0, 0, w, tb_b, COL_TITLE_BG);
        fill_rgb(hdc, 0, 0, w, 3, COL_TITLE_HI);
        fill_rgb(hdc, 0, tb_b, w, tb_b + 1, COL_BORDER_MOSS);
    }

    // 2. Clickable pixel mushroom icon in titlebar (presses down slightly on hover!)
    let mush_hover = HOVER_MUSH.load(Ordering::Relaxed);
    let m_off = if mush_hover { 1 } else { 0 };
    if mush_hover {
        fill_rgb(
            hdc,
            11,
            7,
            31,
            27,
            if xp { rgb(0, 62, 178) } else { rgb(156, 170, 136) },
        );
    }
    draw_pixel_mushroom(hdc, 14 + m_off, 10 + m_off, if xp { rgb(28, 32, 42) } else { COL_TITLE_TXT });

    unsafe { SelectObject(hdc, font_title); }
    draw_text(
        hdc,
        "gemini.usage ~",
        RECT { left: 34, top: 2, right: BTN_MIN_L - 8, bottom: tb_b },
        if xp { COL_WHITE } else { COL_TITLE_TXT },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // 3. Titlebar buttons: [_] [×]
    let font_btn = create_font(-13, FW_BOLD, false, "Segoe UI Symbol");
    unsafe { SelectObject(hdc, font_btn); }
    if xp {
        // XP Blue Minimize
        fill_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_B, XP_MIN_BG);
        fill_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_T + 2, XP_MIN_HI);
        frame_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_B, COL_WHITE);
        fill_rgb(hdc, BTN_MIN_L + 6, BTN_B - 6, BTN_MIN_R - 6, BTN_B - 4, COL_WHITE);
        // XP Red Close
        fill_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_B, XP_CLOSE_BG);
        fill_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_T + 2, XP_CLOSE_HI);
        frame_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_B, COL_WHITE);
        draw_text(
            hdc,
            "×",
            RECT { left: BTN_CLOSE_L, top: BTN_T - 2, right: BTN_CLOSE_R, bottom: BTN_B },
            COL_WHITE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    } else {
        // Cottagecore Minimize
        fill_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_B, COL_PAPER);
        fill_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_T + 1, COL_WHITE);
        fill_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_L + 1, BTN_B, COL_WHITE);
        frame_rgb(hdc, BTN_MIN_L, BTN_T, BTN_MIN_R, BTN_B, COL_BORDER_MOSS);
        fill_rgb(hdc, BTN_MIN_L + 6, BTN_B - 6, BTN_MIN_R - 6, BTN_B - 4, COL_TITLE_TXT);
        // Cottagecore Close
        fill_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_B, rgb(224, 152, 144));
        fill_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_T + 1, rgb(244, 198, 192));
        fill_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_L + 1, BTN_B, rgb(244, 198, 192));
        frame_rgb(hdc, BTN_CLOSE_L, BTN_T, BTN_CLOSE_R, BTN_B, COL_BORDER_MOSS);
        draw_text(
            hdc,
            "×",
            RECT { left: BTN_CLOSE_L, top: BTN_T - 2, right: BTN_CLOSE_R, bottom: BTN_B },
            rgb(92, 42, 38),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    unsafe { DeleteObject(font_btn); }

    // 4. Inner content panel
    let p_l = 10;
    let p_t = tb_b + 8;
    let p_r = w - 10;
    let p_b = h - 10;
    if xp {
        fill_rgb(hdc, p_l, p_t, p_r, p_b, XP_PANEL_BG);
        frame_rgb(hdc, p_l, p_t, p_r, p_b, XP_PANEL_EDGE);
    } else {
        fill_rgb(hdc, p_l + 2, p_t + 2, p_r + 2, p_b + 2, COL_SHADOW);
        fill_rgb(hdc, p_l, p_t, p_r, p_b, COL_PAPER);
        frame_rgb(hdc, p_l, p_t, p_r, p_b, COL_BORDER_MOSS);
        draw_daisy(hdc, p_l + 15, p_t + 16);
        draw_daisy(hdc, p_r - 16, p_t + 16);
    }

    let snap = unsafe { *SNAP.0.get() };
    unsafe { SelectObject(hdc, font_sub); }
    let subtitle = if english {
        "·  remaining quota · gemini models  ·"
    } else {
        "·  cuota restante · modelos gemini  ·"
    };
    draw_text(
        hdc,
        subtitle,
        RECT { left: p_l + 28, top: p_t + 7, right: p_r - 28, bottom: p_t + 24 },
        if xp { XP_MUTED } else { COL_MUTED },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let sec_l = p_l + 18;
    let sec_r = p_r - 18;

    // 5. Weekly Quota
    draw_quota_section(
        hdc,
        sec_l,
        sec_r,
        p_t + 28,
        if english { "Weekly remaining" } else { "Semanal restante" },
        snap.weekly_pct,
        snap.weekly_reset_unix,
        snap.has_data,
        english,
        xp,
        COL_SAGE,
        COL_SAGE_HI,
        COL_SAGE_EDGE,
        font_label,
        font_pct,
        font_mono,
    );

    // Divider
    let div_y = p_t + 104;
    if xp {
        fill_rgb(hdc, sec_l, div_y, sec_r, div_y + 1, rgb(216, 212, 198));
        fill_rgb(hdc, sec_l, div_y + 1, sec_r, div_y + 2, COL_WHITE);
    } else {
        let mid = (sec_l + sec_r) / 2;
        let mut x = sec_l;
        while x < sec_r {
            if x < mid - 12 || x > mid + 12 {
                fill_rgb(hdc, x, div_y, (x + 4).min(sec_r), div_y + 1, COL_STITCH);
            }
            x += 8;
        }
        draw_sparkle(hdc, mid, div_y, COL_ROSE);
    }

    // 6. 5-Hour Quota
    draw_quota_section(
        hdc,
        sec_l,
        sec_r,
        p_t + 114,
        if english { "5-hour remaining" } else { "5 horas restante" },
        snap.five_h_pct,
        snap.five_h_reset_unix,
        snap.has_data,
        english,
        xp,
        COL_ROSE,
        COL_ROSE_HI,
        COL_ROSE_EDGE,
        font_label,
        font_pct,
        font_mono,
    );

    // Outer frame
    frame_rgb(hdc, 0, 0, w, h, if xp { XP_BORDER } else { COL_BORDER_MOSS });

    unsafe {
        BitBlt(hdc_screen, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
        SelectObject(hdc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(hdc);
        DeleteObject(font_title);
        DeleteObject(font_sub);
        DeleteObject(font_label);
        DeleteObject(font_pct);
        DeleteObject(font_mono);
    }
}

/// Crisp 16x16 pixel-art cottagecore toadstool HICON (for taskbar, window & tray).
fn create_mushroom_icon() -> HICON {
    const ART: [&[u8; 16]; 16] = [
        b"................",
        b".....######.....",
        b"...##RRRRRR##...",
        b"..#RRRRWWRRRR#..",
        b".#RRWWWRRRRWW#..",
        b".#RRWWWRRRRWW#..",
        b"#RRRRRRRRRRRRR#.",
        b"#RRRRRWWWRRRRR#.",
        b"###############.",
        b"....#SSSSSS#....",
        b"....#SSSSSS#....",
        b"....#SSSSSS#....",
        b"...#SSSSSSSS#...",
        b"...#SSSSSSSS#...",
        b"....########....",
        b"................",
    ];
    let mut pixels = [0u32; 16 * 16];
    let mut mask = [0u8; 16 * 2];
    for y in 0..16 {
        for x in 0..16 {
            let ch = ART[y][x];
            pixels[y * 16 + x] = match ch {
                b'#' => 0xFF3A462Eu32,
                b'R' => 0xFFCC685Cu32,
                b'W' => 0xFFFFFBF2u32,
                b'S' => 0xFFF5EBD8u32,
                _ => 0x00000000u32,
            };
            if ch == b'.' {
                mask[y * 2 + (x / 8)] |= 0x80 >> (x % 8);
            }
        }
    }
    unsafe {
        let h_color = CreateBitmap(16, 16, 1, 32, pixels.as_ptr() as *const core::ffi::c_void);
        let h_mask = CreateBitmap(16, 16, 1, 1, mask.as_ptr() as *const core::ffi::c_void);
        let ii = ICONINFO {
            fIcon: TRUE,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: h_mask,
            hbmColor: h_color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(h_color);
        DeleteObject(h_mask);
        icon
    }
}

fn autostart_enabled() -> bool {
    let mut sub = [0u16; 64];
    to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Run", &mut sub);
    let mut val = [0u16; 32];
    to_wide_null("Geminardo", &mut val);
    unsafe {
        let mut hkey: isize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut ty: DWORD = 0;
        let mut sz: DWORD = 0;
        let res = RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut ty, ptr::null_mut(), &mut sz);
        RegCloseKey(hkey);
        res == 0 && sz > 0
    }
}

fn toggle_autostart() {
    let enabled = autostart_enabled();
    let mut sub = [0u16; 64];
    to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Run", &mut sub);
    let mut val = [0u16; 32];
    to_wide_null("Geminardo", &mut val);
    unsafe {
        let mut hkey: isize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_WRITE, &mut hkey) != 0 {
            return;
        }
        if enabled {
            RegDeleteValueW(hkey, val.as_ptr());
        } else {
            let mut path = [0u16; 260];
            let n = GetModuleFileNameW(ptr::null_mut(), path.as_mut_ptr(), path.len() as DWORD) as usize;
            if n > 0 {
                let bytes = ((n + 1) * 2) as DWORD;
                RegSetValueExW(hkey, val.as_ptr(), 0, REG_SZ, path.as_ptr() as *const u8, bytes);
            }
        }
        RegCloseKey(hkey);
    }
}

fn show_mushroom_menu(hwnd: HWND) {
    let en = LANG_EN.load(Ordering::Relaxed);
    let xp = SKIN_XP.load(Ordering::Relaxed);
    let auto = autostart_enabled();
    unsafe {
        let menu = CreatePopupMenu();
        let mut s_es = [0u16; 32];
        let mut s_en = [0u16; 32];
        let mut s_cot = [0u16; 32];
        let mut s_xp = [0u16; 32];
        let mut s_auto = [0u16; 48];
        let mut s_exit = [0u16; 32];

        to_wide_null(if en { "Spanish (Español)" } else { "Español" }, &mut s_es);
        to_wide_null(if en { "English" } else { "Inglés (English)" }, &mut s_en);
        to_wide_null(if en { "Skin: Cottagecore" } else { "Tema: Cottagecore" }, &mut s_cot);
        to_wide_null(if en { "Skin: Windows XP" } else { "Tema: Windows XP" }, &mut s_xp);
        to_wide_null(
            if en { "Start with Windows" } else { "Abrir al iniciar Windows" },
            &mut s_auto,
        );
        to_wide_null(if en { "Exit" } else { "Salir" }, &mut s_exit);

        AppendMenuW(menu, MF_STRING | if !en { MF_CHECKED } else { 0 }, ID_MENU_LANG_ES, s_es.as_ptr());
        AppendMenuW(menu, MF_STRING | if en { MF_CHECKED } else { 0 }, ID_MENU_LANG_EN, s_en.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING | if !xp { MF_CHECKED } else { 0 }, ID_MENU_SKIN_COTTAGE, s_cot.as_ptr());
        AppendMenuW(menu, MF_STRING | if xp { MF_CHECKED } else { 0 }, ID_MENU_SKIN_XP, s_xp.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING | if auto { MF_CHECKED } else { 0 }, ID_MENU_AUTOSTART, s_auto.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, ID_MENU_EXIT, s_exit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
    }
}

fn add_tray_icon(hwnd: HWND, icon: HICON) {
    let mut nid = unsafe { core::mem::zeroed::<NOTIFYICONDATAW>() };
    nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    to_wide_null("gemini.usage ~", &mut nid.szTip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid); }
}

fn update_tray_tip(hwnd: HWND) {
    let mut nid = unsafe { core::mem::zeroed::<NOTIFYICONDATAW>() };
    nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = NIF_TIP;
    let snap = unsafe { *SNAP.0.get() };
    let mut tip = StackBuf::<128>::new();
    if snap.has_data {
        let f10 = ((snap.five_h_pct * 10.0) + 0.5) as i32;
        let _ = write!(tip, "{}.{}%", f10 / 10, f10 % 10);
    } else {
        let _ = write!(tip, "--.-%");
    }
    to_wide_null(tip.as_str(), &mut nid.szTip);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut nid); }
}

fn remove_tray_icon(hwnd: HWND) {
    let mut nid = unsafe { core::mem::zeroed::<NOTIFYICONDATAW>() };
    nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    unsafe { Shell_NotifyIconW(NIM_DELETE, &mut nid); }
}

fn show_tray_menu(hwnd: HWND) {
    let en = LANG_EN.load(Ordering::Relaxed);
    unsafe {
        let menu = CreatePopupMenu();
        let mut s_show = [0u16; 32];
        let mut s_ref = [0u16; 32];
        let mut s_exit = [0u16; 32];
        to_wide_null(if en { "Show quota" } else { "Mostrar cuota" }, &mut s_show);
        to_wide_null(if en { "Refresh" } else { "Actualizar" }, &mut s_ref);
        to_wide_null(if en { "Exit" } else { "Salir" }, &mut s_exit);

        AppendMenuW(menu, MF_STRING, ID_MENU_SHOW, s_show.as_ptr());
        AppendMenuW(menu, MF_STRING, ID_MENU_REFRESH, s_ref.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, ID_MENU_EXIT, s_exit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_QUOTA_UPDATED => {
            FETCHING.store(false, Ordering::SeqCst);
            let mut new_snap = *Box::from_raw(lparam as *mut QuotaSnapshot);
            new_snap.ram_kb = (get_ram_bytes() / 1024) as u32;
            let cur = &mut *SNAP.0.get();
            if new_snap.ok {
                *cur = new_snap;
            } else {
                cur.loading = false;
                cur.ok = false;
            }
            update_tray_tip(hwnd);
            if IS_VISIBLE.load(Ordering::Relaxed) {
                InvalidateRect(hwnd, ptr::null(), FALSE);
            }
            trim_working_set();
            0
        }
        WM_TIMER => {
            if wparam == TIMER_POLL_ID {
                spawn_fetch(hwnd);
            } else if wparam == TIMER_UI_ID {
                update_tray_tip(hwnd);
                if IS_VISIBLE.load(Ordering::Relaxed) {
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                } else {
                    trim_working_set();
                }
            }
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_F5 || wparam == VK_R {
                spawn_fetch(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let inside = x >= MUSH_L && x <= MUSH_R && y >= MUSH_T && y <= MUSH_B;
            let prev = HOVER_MUSH.swap(inside, Ordering::Relaxed);
            if prev != inside {
                InvalidateRect(hwnd, ptr::null(), FALSE);
            }
            if inside {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND));
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let on_mush = x >= MUSH_L && x <= MUSH_R && y >= MUSH_T && y <= MUSH_B;
            let on_btn = y >= BTN_T
                && y <= BTN_B
                && ((x >= BTN_MIN_L && x <= BTN_MIN_R)
                    || (x >= BTN_CLOSE_L && x <= BTN_CLOSE_R));
            if y < TITLEBAR_H && !on_btn && !on_mush {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if x >= MUSH_L && x <= MUSH_R && y >= MUSH_T && y <= MUSH_B {
                show_mushroom_menu(hwnd);
            } else if y >= BTN_T && y <= BTN_B {
                if (x >= BTN_MIN_L && x <= BTN_MIN_R) || (x >= BTN_CLOSE_L && x <= BTN_CLOSE_R) {
                    IS_VISIBLE.store(false, Ordering::Relaxed);
                    ShowWindow(hwnd, SW_HIDE);
                    trim_working_set();
                }
            }
            0
        }
        WM_SETCURSOR => DefWindowProcW(hwnd, msg, wparam, lparam),
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = core::mem::zeroed::<PAINTSTRUCT>();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_ui(hwnd, hdc);
            EndPaint(hwnd, &ps);
            trim_working_set();
            0
        }
        WM_TRAY => {
            let ev = lparam as UINT;
            if ev == WM_LBUTTONUP {
                IS_VISIBLE.store(true, Ordering::Relaxed);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
                InvalidateRect(hwnd, ptr::null(), FALSE);
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_MENU_LANG_ES => {
                    LANG_EN.store(false, Ordering::Relaxed);
                    update_tray_tip(hwnd);
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                }
                ID_MENU_LANG_EN => {
                    LANG_EN.store(true, Ordering::Relaxed);
                    update_tray_tip(hwnd);
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                }
                ID_MENU_SKIN_COTTAGE => {
                    SKIN_XP.store(false, Ordering::Relaxed);
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                }
                ID_MENU_SKIN_XP => {
                    SKIN_XP.store(true, Ordering::Relaxed);
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                }
                ID_MENU_AUTOSTART => {
                    toggle_autostart();
                }
                ID_MENU_SHOW => {
                    IS_VISIBLE.store(true, Ordering::Relaxed);
                    ShowWindow(hwnd, SW_SHOW);
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                    InvalidateRect(hwnd, ptr::null(), FALSE);
                }
                ID_MENU_HIDE => {
                    IS_VISIBLE.store(false, Ordering::Relaxed);
                    ShowWindow(hwnd, SW_HIDE);
                    trim_working_set();
                }
                ID_MENU_REFRESH => {
                    spawn_fetch(hwnd);
                }
                ID_MENU_EXIT => {
                    KillTimer(hwnd, TIMER_POLL_ID);
                    KillTimer(hwnd, TIMER_UI_ID);
                    remove_tray_icon(hwnd);
                    PostQuitMessage(0);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            IS_VISIBLE.store(false, Ordering::Relaxed);
            ShowWindow(hwnd, SW_HIDE);
            trim_working_set();
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_POLL_ID);
            KillTimer(hwnd, TIMER_UI_ID);
            remove_tray_icon(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let mushroom_icon = create_mushroom_icon();
        let mut class_name = [0u16; 32];
        to_wide_null("GeminiUsageCottageClass", &mut class_name);
        let mut win_title = [0u16; 64];
        to_wide_null("Geminardo", &mut win_title);

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: mushroom_icon,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let style = WS_POPUP | WS_VISIBLE;
        let ex_style = WS_EX_APPWINDOW | WS_EX_TOPMOST;
        let win_w = CLIENT_W;
        let win_h = CLIENT_H;

        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = (sx - win_w) / 2;
        let y = (sy - win_h) / 2;

        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            win_title.as_ptr(),
            style,
            x, y, win_w, win_h,
            ptr::null_mut(), ptr::null_mut(), hinst, ptr::null_mut(),
        );
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, mushroom_icon as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, mushroom_icon as LPARAM);
        let rgn = CreateRoundRectRgn(0, 0, win_w + 1, win_h + 1, 18, 18);
        SetWindowRgn(hwnd, rgn, TRUE);
        MAIN_HWND_RAW.store(hwnd as isize, Ordering::SeqCst);

        add_tray_icon(hwnd, mushroom_icon);
        update_tray_tip(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        spawn_fetch(hwnd);
        SetTimer(hwnd, TIMER_POLL_ID, TIMER_POLL_MS, ptr::null());
        SetTimer(hwnd, TIMER_UI_ID, TIMER_UI_MS, ptr::null());

        let mut msg = core::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
