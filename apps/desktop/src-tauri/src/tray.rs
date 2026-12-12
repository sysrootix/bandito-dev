use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Wry,
};

struct Quota(MenuItem<Wry>);

#[tauri::command]
pub fn update_tray_quota_summary(app: AppHandle, label: String) -> tauri::Result<()> {
    if let Some(item) = app.try_state::<Quota>() {
        item.0.set_text(label)?;
    }
    Ok(())
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn quick_capture(app: AppHandle) {
    show(&app);
    let _ = app.emit_to("main", "bandito:quick-capture", ());
}

pub fn setup(app: &tauri::App) {
    if let Err(error) = install_tray(app) {
        eprintln!("Tray unavailable: {error}");
    }
    #[cfg(target_os = "macos")]
    mac::register(app.handle().clone());
    #[cfg(any(windows, target_os = "linux"))]
    {
        let handle = app.handle().clone();
        let _ = std::thread::Builder::new()
            .name("quick-capture".into())
            .spawn(move || {
                #[cfg(windows)]
                listen(handle);
                #[cfg(target_os = "linux")]
                let _ = listen(handle);
            });
    }
}

fn install_tray(app: &tauri::App) -> tauri::Result<()> {
    let name = &app.package_info().name;
    let item = |id: &str, title: &str| MenuItem::with_id(app, id, title, true, None::<&str>);
    let open = item("open", &format!("Open {name}"))?;
    let capture = item("capture", "Quick Capture (⌥Space / Alt+Space)")?;
    let sync = item("sync", "Sync Now")?;
    let quota = MenuItem::new(app, "AI quota —", false, None::<&str>)?;
    let quit = item("quit", &format!("Quit {name}"))?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &capture,
            &PredefinedMenuItem::separator(app)?,
            &sync,
            &quota,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut tray = TrayIconBuilder::new()
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(name);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id().as_ref() {
        "open" => show(app),
        "capture" => quick_capture(app.clone()),
        "sync" => {
            let _ = app.emit_to("main", "bandito:tray-sync", ());
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            show(tray.app_handle());
        }
    })
    .build(app)?;
    app.manage(Quota(quota));
    Ok(())
}

// Register on the application event loop. Carbon returns an error if another
// application owns the chord. No accessibility permission or key monitor needed.
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{ffi::c_void, ptr, sync::OnceLock};
    type Handle = *mut c_void;
    #[repr(C)]
    #[derive(PartialEq)]
    struct Pair(u32, u32);
    const ID: Pair = Pair(u32::from_be_bytes(*b"BnQC"), 1);
    static APP: OnceLock<AppHandle> = OnceLock::new();

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn GetApplicationEventTarget() -> Handle;
        fn RegisterEventHotKey(
            key: u32,
            modifiers: u32,
            id: Pair,
            target: Handle,
            options: u32,
            out: *mut Handle,
        ) -> i32;
        fn UnregisterEventHotKey(key: Handle) -> i32;
        fn InstallEventHandler(
            target: Handle,
            callback: extern "C" fn(Handle, Handle, Handle) -> i32,
            count: u32,
            types: *const Pair,
            data: Handle,
            out: *mut Handle,
        ) -> i32;
        fn GetEventParameter(
            event: Handle,
            name: u32,
            kind: u32,
            actual: *mut u32,
            size: u32,
            written: *mut u32,
            data: *mut Pair,
        ) -> i32;
    }

    extern "C" fn pressed(_: Handle, event: Handle, _: Handle) -> i32 {
        let mut id = Pair(0, 0);
        // SAFETY: Carbon supplies the live event and writes one EventHotKeyID.
        let status = unsafe {
            GetEventParameter(
                event,
                u32::from_be_bytes(*b"----"),
                u32::from_be_bytes(*b"hkid"),
                ptr::null_mut(),
                8,
                ptr::null_mut(),
                &mut id,
            )
        };
        if status != 0 || id != ID {
            return -9874;
        } // eventNotHandledErr
        if let Some(app) = APP.get() {
            quick_capture(app.clone());
        }
        0
    }

    pub fn register(app: AppHandle) {
        // SAFETY: setup runs on the main thread. Carbon copies the event spec
        // and the callback and its application handle live until process exit.
        unsafe {
            let target = GetApplicationEventTarget();
            let mut key = ptr::null_mut();
            // kVK_Space, optionKey, kEventHotKeyExclusive
            if RegisterEventHotKey(49, 1 << 11, ID, target, 1, &mut key) != 0 {
                return;
            }
            let _ = APP.set(app);
            let pressed_event = Pair(u32::from_be_bytes(*b"keyb"), 5);
            if InstallEventHandler(
                target,
                pressed,
                1,
                &pressed_event,
                ptr::null_mut(),
                ptr::null_mut(),
            ) != 0
            {
                UnregisterEventHotKey(key);
            }
        }
    }
}

#[cfg(windows)]
fn listen(app: AppHandle) {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    // SAFETY: a null HWND associates this registration with this dedicated
    // thread. GetMessageW fills a valid MSG before we inspect it.
    unsafe {
        let hwnd = std::ptr::null_mut();
        if RegisterHotKey(hwnd, 1, MOD_ALT | MOD_NOREPEAT, VK_SPACE.into()) == 0 {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, hwnd, WM_HOTKEY, WM_HOTKEY) > 0 {
            quick_capture(app.clone());
        }
        UnregisterHotKey(hwnd, 1);
    }
}

#[cfg(target_os = "linux")]
fn listen(app: AppHandle) -> anyhow::Result<()> {
    use x11rb::{
        connection::Connection,
        protocol::{xproto::*, Event},
    };
    let (conn, screen) = x11rb::connect(None)?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let keys = conn
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)?
        .reply()?;
    let Some(pos) = keys
        .keysyms
        .chunks(usize::from(keys.keysyms_per_keycode).max(1))
        .position(|row| row.first() == Some(&32))
    else {
        return Ok(());
    };
    let space = setup.min_keycode + pos as u8;
    for mask in [
        ModMask::M1,
        ModMask::M1 | ModMask::LOCK,
        ModMask::M1 | ModMask::M2,
        ModMask::M1 | ModMask::M2 | ModMask::LOCK,
    ] {
        conn.grab_key(false, root, mask, space, GrabMode::ASYNC, GrabMode::ASYNC)?
            .check()?;
    }
    while let Ok(event) = conn.wait_for_event() {
        if matches!(event, Event::KeyPress(_)) {
            quick_capture(app.clone());
        }
    }
    Ok(())
}
