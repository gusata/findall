//! Tudo que fala direto com a API do Windows.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;

use base64::Engine;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, SHEmptyRecycleBinW, ShellExecuteW, ShellLink,
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, WM_SETTINGCHANGE,
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

pub fn hidden(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Abre arquivo/atalho/URL/pasta como o Explorer faria. `verb = Some("runas")` pede admin.
pub fn shell_execute(target: &str, verb: Option<&str>) -> Result<(), String> {
    com_init();
    let file = HSTRING::from(target);
    let verb = verb.map(HSTRING::from);
    let r = unsafe {
        ShellExecuteW(
            None,
            verb.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = r.0 as isize;
    if code > 32 {
        Ok(())
    } else if code == 5 {
        Err("Acesso negado (ou o pedido de admin foi cancelado)".into())
    } else {
        Err(format!("Não consegui abrir (erro {code})"))
    }
}

/// Destino real de um atalho .lnk.
pub fn lnk_target(path: &str) -> Option<String> {
    com_init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let s = String::from_utf16_lossy(&buf[..len]);
        (!s.is_empty()).then_some(s)
    }
}

/// Abre o Explorer com o arquivo selecionado (resolve .lnk para o alvo).
pub fn reveal(path: &str) -> Result<(), String> {
    let target = if path.to_lowercase().ends_with(".lnk") {
        lnk_target(path).unwrap_or_else(|| path.to_string())
    } else {
        path.to_string()
    };
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{target}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn run_in_terminal(cmd: &str) -> Result<(), String> {
    let utf16: Vec<u8> = cmd.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    let mut c = Command::new("powershell");
    c.args(["-NoExit", "-NoLogo", "-EncodedCommand", &encoded])
        .creation_flags(CREATE_NEW_CONSOLE);
    if let Ok(home) = std::env::var("USERPROFILE") {
        c.current_dir(home);
    }
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn kill_tree(pid: u32) {
    let _ = hidden("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
}

pub fn kill_image(name: &str) -> Result<(), String> {
    let out = hidden("taskkill").args(["/F", "/T", "/IM", name]).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn processes() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.push(String::from_utf16_lossy(&e.szExeFile[..len]));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Simula Ctrl+V na janela em foco.
pub fn send_paste() {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let v = b'V' as u16;
    let inputs = [key(VK_CONTROL.0, false), key(v, false), key(v, true), key(VK_CONTROL.0, true)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn round_corners(hwnd: *mut c_void) {
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            HWND(hwnd),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            size_of_val(&pref) as u32,
        );
    }
}

pub fn empty_recycle_bin() -> Result<(), String> {
    unsafe {
        // Falha quando a lixeira já está vazia: tudo bem.
        let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
    }
    Ok(())
}

pub fn suspend() -> Result<(), String> {
    hidden("rundll32.exe")
        .arg("powrprof.dll,SetSuspendState")
        .args(["0", "1", "0"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn toggle_dark_mode() -> Result<(), String> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let out = hidden("reg")
        .args(["query", KEY, "/v", "AppsUseLightTheme"])
        .output()
        .map_err(|e| e.to_string())?;
    let is_light = !String::from_utf8_lossy(&out.stdout).contains("0x0");
    let new = if is_light { "0" } else { "1" };
    for value in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        hidden("reg")
            .args(["add", KEY, "/v", value, "/t", "REG_DWORD", "/d", new, "/f"])
            .status()
            .map_err(|e| e.to_string())?;
    }
    let param = HSTRING::from("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(param.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    Ok(())
}

/// PNG do ícone de um arquivo, atalho ou app do shell.
pub fn icon_png(parsing_name: &str, size: i32) -> Option<Vec<u8>> {
    com_init();
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(parsing_name), None).ok()?;
        let hbm = factory
            .GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let png = hbitmap_to_png(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        png
    }
}

unsafe fn hbitmap_to_png(hbm: HBITMAP) -> Option<Vec<u8>> {
    let mut bm = BITMAP::default();
    if GetObjectW(HGDIOBJ(hbm.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let hdc = GetDC(None);
    let lines = GetDIBits(hdc, hbm, 0, h as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, hdc);
    if lines == 0 {
        return None;
    }
    // BGRA pré-multiplicado → RGBA normal.
    let has_alpha = buf.chunks(4).any(|p| p[3] != 0);
    for px in buf.chunks_mut(4) {
        px.swap(0, 2);
        if !has_alpha {
            px[3] = 255;
        } else if px[3] > 0 && px[3] < 255 {
            let a = px[3] as u32;
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&buf).ok()?;
    }
    Some(out)
}

// ---------- foco e janelas ----------

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow,
    GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WS_EX_TOOLWINDOW,
};

/// Traz a janela para a frente mesmo quando o Windows bloquearia o "roubo de foco":
/// liga temporariamente a fila de input da thread em foco à nossa.
pub fn force_foreground(hwnd: *mut c_void) {
    unsafe {
        let hwnd = HWND(hwnd);
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attach = fg_thread != 0 && fg_thread != me;
        if attach {
            let _ = AttachThreadInput(me, fg_thread, true);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attach {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

pub struct WinInfo {
    pub hwnd: i64,
    pub title: String,
    pub exe: Option<String>,
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Janelas que aparecem no Alt+Tab (visíveis, com título, sem dono, não "cloaked").
pub fn list_windows() -> Vec<WinInfo> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let out = &mut *(lparam.0 as *mut Vec<(HWND, u32)>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        out.push((hwnd, pid));
        windows::core::BOOL(1)
    }
    let mut raw: Vec<(HWND, u32)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut raw as *mut _ as isize));
    }
    let me = unsafe { GetCurrentProcessId() };
    let mut out = Vec::new();
    for (hwnd, pid) in raw {
        unsafe {
            if pid == me || !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                continue;
            }
            if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
            if cloaked != 0 {
                continue;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(hwnd, &mut buf);
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            if title == "Program Manager" {
                continue;
            }
            out.push(WinInfo { hwnd: hwnd.0 as i64, title, exe: process_path(pid) });
        }
    }
    out
}

pub fn focus_window(hwnd: i64) -> Result<(), String> {
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        if !IsWindow(Some(h)).as_bool() {
            return Err("Essa janela já foi fechada".into());
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
    }
    force_foreground(hwnd as *mut c_void);
    Ok(())
}

/// (dia, mês, ano, hora, minuto) no fuso local.
pub fn local_time() -> (u16, u16, u16, u16, u16) {
    let t = unsafe { GetLocalTime() };
    (t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute)
}

// ---------- clipboard privado ----------

use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

/// O conteúdo atual pediu para não ser guardado em histórico? Gerenciadores de senha
/// (KeePass, Bitwarden, 1Password...) marcam o que copiam com estes formatos; o Win+V respeita.
pub fn clipboard_is_private() -> bool {
    unsafe {
        let fmt = |name: &str| RegisterClipboardFormatW(&HSTRING::from(name));
        for name in ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"] {
            if IsClipboardFormatAvailable(fmt(name)).is_ok() {
                return true;
            }
        }
        // CanIncludeInClipboardHistory = 0 também significa "não guarde".
        let can_include = fmt("CanIncludeInClipboardHistory");
        if IsClipboardFormatAvailable(can_include).is_err() {
            return false;
        }
        if OpenClipboard(None).is_err() {
            return true; // na dúvida, não guarda
        }
        let mut private = true;
        if let Ok(h) = GetClipboardData(can_include) {
            let mem = HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u32;
            if !p.is_null() {
                private = *p == 0;
                let _ = GlobalUnlock(mem);
            }
        }
        let _ = CloseClipboard();
        private
    }
}

// ---------- sem flash ao abrir/fechar ----------

use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

fn dwm_bool(hwnd: HWND, attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, on: bool) {
    let value = windows::core::BOOL(on as i32);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, &value as *const _ as *const c_void, size_of_val(&value) as u32);
    }
}

/// O Windows está em tema escuro (para apps)?
pub fn system_dark() -> bool {
    let mut data = 1u32;
    let mut size = size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            &HSTRING::from("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    r.is_ok() && data == 0
}

/// Prepara o popup:
/// - sem a animação de fade do Windows: aparece e some na hora (decisão de design);
/// - janela marcada com o tema do sistema: quando inativa (instantes antes de sumir e logo ao
///   aparecer), o acrylic/mica vira uma cor sólida, que sem isso é clara mesmo no tema escuro.
pub fn prepare_popup(hwnd: *mut c_void) {
    let hwnd = HWND(hwnd);
    dwm_bool(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, true);
    dwm_bool(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, system_dark());
}

// ---------- cloak: esconder sem esconder ----------

use windows::Win32::Graphics::Dwm::DWMWA_CLOAK;

/// Torna a janela invisível (ou visível de novo) sem escondê-la de verdade: ela continua
/// "mostrada" e o WebView2 continua desenhando. Ao revelar, o quadro já está pronto
/// (sem a corrida entre o fundo da janela e o primeiro quadro da página = sem flash).
pub fn cloak(hwnd: *mut c_void, on: bool) {
    dwm_bool(HWND(hwnd), DWMWA_CLOAK, on);
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Devolve o foco para uma janela, se ela ainda existir.
pub fn activate(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut c_void);
    if hwnd == 0 || !unsafe { IsWindow(Some(h)) }.as_bool() {
        return false;
    }
    force_foreground(h.0);
    foreground_window() == hwnd
}

// ---------- popup do player ----------

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE,
};

/// (esquerda, topo, largura, altura), em pixels físicos.
pub fn window_rect(hwnd: *mut c_void) -> Option<(i32, i32, i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd), &mut r) }.ok()?;
    Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// Move a janela pra (x, y) logo abaixo de `behind` na ordem Z (fica atrás dela), sem ativar.
pub fn move_behind(hwnd: *mut c_void, behind: *mut c_void, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd),
            Some(HWND(behind)),
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        );
    }
}

/// Espera o próximo quadro do compositor (anima no ritmo da tela, sem depender do timer).
pub fn wait_frame() {
    unsafe {
        let _ = DwmFlush();
    }
}

use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};

/// Janela de nível superior que contém `hwnd` (o WebView2 por dentro conta como a janela dele).
pub fn root(hwnd: isize) -> isize {
    if hwnd == 0 {
        return 0;
    }
    unsafe { GetAncestor(HWND(hwnd as *mut c_void), GA_ROOT).0 as isize }
}
