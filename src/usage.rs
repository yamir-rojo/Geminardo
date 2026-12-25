use crate::win32::*;
use core::fmt::Write as _;
use core::ptr;

pub struct StackBuf<const N: usize> {
    data: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    pub const fn new() -> Self {
        Self {
            data: [0; N],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        unsafe { core::str::from_utf8_unchecked(&self.data[..self.len]) }
    }
}

impl<const N: usize> core::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let take = if bytes.len() < avail {
            bytes.len()
        } else {
            avail
        };
        self.data[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct QuotaSnapshot {
    pub has_data: bool,
    pub ok: bool,
    pub loading: bool,
    pub weekly_pct: f32,     // 0.0..=100.0
    pub five_h_pct: f32,     // 0.0..=100.0
    pub weekly_reset_unix: i64,
    pub five_h_reset_unix: i64,
    pub last_hour: u16,
    pub last_min: u16,
    pub ram_kb: u32,
}

impl QuotaSnapshot {
    pub const fn new() -> Self {
        Self {
            has_data: false,
            ok: false,
            loading: true,
            weekly_pct: 0.0,
            five_h_pct: 0.0,
            weekly_reset_unix: 0,
            five_h_reset_unix: 0,
            last_hour: 0,
            last_min: 0,
            ram_kb: 0,
        }
    }
}

/// Runs `"%LOCALAPPDATA%\agy\bin\agy.exe" usage --json` with zero console window.
pub fn fetch_gemini_quota() -> QuotaSnapshot {
    let mut snap = QuotaSnapshot::new();
    snap.loading = false;

    let mut cmd_buf = [0u16; 320];
    if !build_agy_command(&mut cmd_buf) {
        return snap;
    }

    let sa = SECURITY_ATTRIBUTES {
        nLength: core::mem::size_of::<SECURITY_ATTRIBUTES>() as DWORD,
        lpSecurityDescriptor: ptr::null_mut(),
        bInheritHandle: TRUE,
    };

    let mut read_pipe: HANDLE = ptr::null_mut();
    let mut write_pipe: HANDLE = ptr::null_mut();
    unsafe {
        if CreatePipe(&mut read_pipe, &mut write_pipe, &sa, 8192) == FALSE {
            return snap;
        }
        // Only the child should inherit the write end
        SetHandleInformation(read_pipe, HANDLE_FLAG_INHERIT, 0);

        let mut si = core::mem::zeroed::<STARTUPINFOW>();
        si.cb = core::mem::size_of::<STARTUPINFOW>() as DWORD;
        si.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
        si.wShowWindow = 0; // SW_HIDE
        si.hStdOutput = write_pipe;
        si.hStdError = write_pipe;
        si.hStdInput = NULL_HANDLE;

        let mut pi = core::mem::zeroed::<PROCESS_INFORMATION>();
        let ok = CreateProcessW(
            ptr::null(),
            cmd_buf.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            TRUE,
            CREATE_NO_WINDOW,
            ptr::null_mut(),
            ptr::null(),
            &si,
            &mut pi,
        );

        // Close our write end immediately so ReadFile terminates on EOF
        CloseHandle(write_pipe);

        if ok == FALSE {
            CloseHandle(read_pipe);
            return snap;
        }

        let mut out = [0u8; 8192];
        let mut total = 0usize;
        while total < out.len() {
            let mut n_read: DWORD = 0;
            let r = ReadFile(
                read_pipe,
                out[total..].as_mut_ptr(),
                (out.len() - total) as DWORD,
                &mut n_read,
                ptr::null_mut(),
            );
            if r == FALSE || n_read == 0 {
                break;
            }
            total += n_read as usize;
        }

        // Wait up to 8s for clean exit
        WaitForSingleObject(pi.hProcess, 8000);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        CloseHandle(read_pipe);

        let mut lt = core::mem::zeroed::<SYSTEMTIME>();
        GetLocalTime(&mut lt);
        snap.last_hour = lt.wHour;
        snap.last_min = lt.wMinute;

        if let Ok(text) = core::str::from_utf8(&out[..total]) {
            if parse_usage_json(text, &mut snap) || parse_usage_tsv(text, &mut snap) {
                snap.has_data = true;
                snap.ok = true;
            }
        }
    }

    snap
}

fn build_agy_command(out: &mut [u16; 320]) -> bool {
    let var = [
        b'L' as u16, b'O' as u16, b'C' as u16, b'A' as u16, b'L' as u16, b'A' as u16,
        b'P' as u16, b'P' as u16, b'D' as u16, b'A' as u16, b'T' as u16, b'A' as u16, 0,
    ];
    let mut env = [0u16; 260];
    let len = unsafe { GetEnvironmentVariableW(var.as_ptr(), env.as_mut_ptr(), env.len() as DWORD) }
        as usize;
    if len == 0 {
        return false;
    }

    let suffix = "\\agy\\bin\\agy.exe\" usage --json";
    let mut pos = 0;
    out[pos] = b'"' as u16;
    pos += 1;
    if pos + len + suffix.len() + 2 >= out.len() {
        return false;
    }
    out[pos..pos + len].copy_from_slice(&env[..len]);
    pos += len;
    for b in suffix.bytes() {
        out[pos] = b as u16;
        pos += 1;
    }
    out[pos] = 0;
    true
}

/// Parses exact `remaining_fraction` and `reset_time` for `gemini-weekly` and `gemini-5h`.
fn parse_usage_json(text: &str, snap: &mut QuotaSnapshot) -> bool {
    let mut found_any = false;
    if let Some((pct, ts)) = parse_bucket(text, "\"id\":\"gemini-weekly\"") {
        snap.weekly_pct = pct;
        snap.weekly_reset_unix = ts;
        found_any = true;
    }
    if let Some((pct, ts)) = parse_bucket(text, "\"id\":\"gemini-5h\"") {
        snap.five_h_pct = pct;
        snap.five_h_reset_unix = ts;
        found_any = true;
    }
    found_any
}

fn parse_bucket(text: &str, marker: &str) -> Option<(f32, i64)> {
    let pos = text.find(marker)?;
    let rest = &text[pos..];
    // Limit search strictly to this bucket object
    let end = rest.find('}').unwrap_or(rest.len());
    let slice = &rest[..end];

    let frac_key = "\"remaining_fraction\":";
    let fpos = slice.find(frac_key)?;
    let fstart = &slice[fpos + frac_key.len()..];
    let frac = parse_f32(fstart)?;
    let pct = (frac * 100.0).clamp(0.0, 100.0);

    let mut ts = 0i64;
    let reset_key = "\"reset_time\":\"";
    if let Some(rpos) = slice.find(reset_key) {
        let rstart = &slice[rpos + reset_key.len()..];
        if let Some(rend) = rstart.find('"') {
            ts = parse_iso8601_utc(&rstart[..rend]).unwrap_or(0);
        }
    }
    Some((pct, ts))
}

/// Fallback parser for plain TSV output:
/// `Gemini Models\tWeekly Limit Remaining\t99%\t2026-12-31T00:27:35Z`
fn parse_usage_tsv(text: &str, snap: &mut QuotaSnapshot) -> bool {
    let mut found_any = false;
    for line in text.lines() {
        let mut parts = line.split('\t');
        let group = match parts.next() {
            Some(g) => g,
            None => continue,
        };
        if !group.contains("Gemini") {
            continue;
        }
        let name = match parts.next() {
            Some(n) => n,
            None => continue,
        };
        let pct_str = match parts.next() {
            Some(p) => p.trim().trim_end_matches('%'),
            None => continue,
        };
        let pct = match parse_f32(pct_str) {
            Some(v) => v.clamp(0.0, 100.0),
            None => continue,
        };
        let ts = parts
            .next()
            .and_then(|s| parse_iso8601_utc(s.trim()))
            .unwrap_or(0);

        if name.contains("Weekly") {
            snap.weekly_pct = pct;
            snap.weekly_reset_unix = ts;
            found_any = true;
        } else if name.contains("Five Hour") || name.contains("5-hour") {
            snap.five_h_pct = pct;
            snap.five_h_reset_unix = ts;
            found_any = true;
        }
    }
    found_any
}

fn parse_f32(s: &str) -> Option<f32> {
    let bytes = s.trim_start().as_bytes();
    let mut i = 0;
    let mut val = 0.0f32;
    let mut saw_digit = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        val = val * 10.0 + (bytes[i] - b'0') as f32;
        saw_digit = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut div = 10.0f32;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            val += (bytes[i] - b'0') as f32 / div;
            div *= 10.0;
            saw_digit = true;
            i += 1;
        }
    }
    if saw_digit {
        Some(val)
    } else {
        None
    }
}

fn parse_u32_slice(s: &str) -> Option<u32> {
    let mut v = 0u32;
    if s.is_empty() {
        return None;
    }
    for &b in s.as_bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (b - b'0') as u32;
    }
    Some(v)
}

/// Converts UTC date/time to Unix seconds (Howard Hinnant's civil-to-days formula).
fn utc_to_unix(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hh * 3600 + mm * 60 + ss
}

fn parse_iso8601_utc(s: &str) -> Option<i64> {
    // Expected: YYYY-MM-DDTHH:MM:SSZ
    if s.len() < 19 {
        return None;
    }
    let y = parse_u32_slice(&s[0..4])? as i64;
    let m = parse_u32_slice(&s[5..7])? as i64;
    let d = parse_u32_slice(&s[8..10])? as i64;
    let hh = parse_u32_slice(&s[11..13])? as i64;
    let mm = parse_u32_slice(&s[14..16])? as i64;
    let ss = parse_u32_slice(&s[17..19])? as i64;
    Some(utc_to_unix(y, m, d, hh, mm, ss))
}

pub fn now_unix_utc() -> i64 {
    unsafe {
        let mut st = core::mem::zeroed::<SYSTEMTIME>();
        GetSystemTime(&mut st);
        utc_to_unix(
            st.wYear as i64,
            st.wMonth as i64,
            st.wDay as i64,
            st.wHour as i64,
            st.wMinute as i64,
            st.wSecond as i64,
        )
    }
}

pub fn format_countdown(reset_unix: i64, english: bool, out: &mut StackBuf<48>) {
    if reset_unix <= 0 {
        let _ = write!(
            out,
            "{}",
            if english {
                "no recent usage"
            } else {
                "sin consumo reciente"
            }
        );
        return;
    }
    let diff = reset_unix - now_unix_utc();
    if diff <= 0 {
        let _ = write!(
            out,
            "{}",
            if english {
                "resetting soon..."
            } else {
                "reiniciando pronto..."
            }
        );
        return;
    }
    let days = diff / 86400;
    let hours = (diff % 86400) / 3600;
    let mins = (diff % 3600) / 60;
    let prefix = if english { "resets in" } else { "renueva en" };
    if days > 0 {
        let _ = write!(out, "{} {}d {}h", prefix, days, hours);
    } else if hours > 0 {
        let _ = write!(out, "{} {}h {:02}m", prefix, hours, mins);
    } else {
        let _ = write!(out, "{} {}m", prefix, mins.max(1));
    }
}
