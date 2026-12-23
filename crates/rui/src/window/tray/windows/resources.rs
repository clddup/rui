//! Resources are staged as a unit; the shell only sees a fully built entry.
use super::*;
use image::{ImageFormat, ImageReader, Limits, imageops::FilterType};

pub(super) struct Entry {
    data: NOTIFYICONDATAW,
    _icon: Icon,
    menu: Menu,
    actions: Vec<Kind>,
}

impl Entry {
    pub(super) fn new(
        hwnd: HWND,
        module: HINSTANCE,
        tray: Tray,
        callback: u32,
    ) -> io::Result<Self> {
        let icon = Icon::new(module, tray.icon.as_deref())?;
        let mut actions = Vec::new();
        let menu = Menu::build(tray.items, &mut actions, false)?;
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: callback,
            hIcon: icon.handle,
            szTip: tooltip(tray.tooltip.as_deref().unwrap_or(&tray.title)),
            Anonymous: NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };
        Ok(Self {
            data,
            _icon: icon,
            menu,
            actions,
        })
    }

    pub(super) fn notify(&self, operation: u32) -> bool {
        // SAFETY: both HWND and HICON outlive the synchronous call.
        unsafe { Shell_NotifyIconW(operation, &self.data) != 0 }
    }

    pub(super) fn callback(&self) -> u32 {
        self.data.uCallbackMessage
    }

    pub(super) fn replace(
        &mut self,
        module: HINSTANCE,
        tray: Tray,
        mut modify: impl FnMut(&Self) -> bool,
    ) -> io::Result<()> {
        // Change the callback message as well, so old native clicks queued
        // before MODIFY cannot be interpreted as clicks on the new entry.
        let next = match self.callback() {
            LAST_CALLBACK => FIRST_CALLBACK,
            current => current + 1,
        };
        let candidate = Self::new(self.data.hWnd, module, tray, next)?;
        if !modify(&candidate) {
            // Reassert the old resources, including their callback. If even
            // that fails, the worker must restore registration or fail open.
            if !modify(self) {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "Windows lost the tray icon",
                ));
            }
            return Err(io::Error::other("Windows could not update the tray icon"));
        }
        *self = candidate;
        Ok(())
    }

    pub(super) fn track(&self, mut point: POINT) -> Option<Kind> {
        let hwnd = self.data.hWnd;
        // SAFETY: the thread owns the window and menu. The nested message
        // pump can request cancellation but cannot replace either resource.
        let choice = unsafe {
            if point.x == -1 && point.y == -1 {
                GetCursorPos(&mut point);
            }
            SetForegroundWindow(hwnd);
            let choice = TrackPopupMenu(
                self.menu.0,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
                point.x,
                point.y,
                0,
                hwnd,
                null(),
            );
            // Required by TrackPopupMenu for subsequent taskbar invocations.
            PostMessageW(hwnd, WM_NULL, 0, 0);
            choice
        };
        self.actions.get((choice as usize).checked_sub(1)?).cloned()
    }
}

pub(super) fn tooltip(text: &str) -> [u16; 128] {
    let mut tip = [0; 128];
    let mut used = 0;
    for c in text.chars() {
        if used + c.len_utf16() >= tip.len() {
            break;
        }
        used += c.encode_utf16(&mut tip[used..]).len();
    }
    tip
}

pub(super) struct Menu(pub(super) HMENU);

impl Menu {
    pub(super) fn build(
        items: Vec<MenuItem>,
        actions: &mut Vec<Kind>,
        parent_disabled: bool,
    ) -> io::Result<Self> {
        // SAFETY: CreatePopupMenu returns an owned handle on success.
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let menu = Self(handle);
        for item in items {
            let disabled = parent_disabled || item.disabled;
            let mut flags = if disabled { MF_GRAYED } else { MF_ENABLED };
            if item.checked {
                flags |= MF_CHECKED;
            }
            let mut child = None;
            let id = match item.kind {
                Kind::Separator => {
                    flags = MF_SEPARATOR;
                    0
                }
                Kind::Submenu(items) => {
                    flags |= MF_POPUP;
                    let submenu = Self::build(items, actions, disabled)?;
                    let id = submenu.0 as usize;
                    child = Some(submenu);
                    id
                }
                _ if disabled => 0,
                kind => {
                    actions.push(kind);
                    actions.len()
                }
            };
            let label: Vec<_> = item
                .label
                .replace('&', "&&")
                .encode_utf16()
                .chain([0])
                .collect();
            // SAFETY: AppendMenu copies the label and assumes ownership of a
            // submenu only on success. DestroyMenu recursively frees children.
            if unsafe { AppendMenuW(handle, flags, id, label.as_ptr()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            std::mem::forget(child);
        }
        Ok(menu)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: only root or unattached menus retain an owner.
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

struct Icon {
    handle: HICON,
    owned: bool,
}

impl Icon {
    fn new(module: HINSTANCE, png: Option<&[u8]>) -> io::Result<Self> {
        let handle = if let Some(bytes) = png {
            let (mask, bgra) = pixels(bytes)?;
            // SAFETY: one 1-bpp AND scanline is 4 bytes, one BGRA scanline
            // is 128 bytes. Both arrays have exactly 32 rows, copied here.
            unsafe { CreateIcon(module, 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr()) }
        } else {
            // SAFETY: rui-build embeds the application icon as resource #1.
            // Both LoadIcon results are shared and must not be destroyed.
            unsafe {
                let app = LoadIconW(module, std::ptr::without_provenance(1));
                if app.is_null() {
                    LoadIconW(null_mut(), IDI_APPLICATION)
                } else {
                    app
                }
            }
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            owned: png.is_some(),
        })
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: CreateIcon returned an unshared icon owned by this entry.
            unsafe {
                DestroyIcon(self.handle);
            }
        }
    }
}

pub(super) fn pixels(bytes: &[u8]) -> io::Result<([u8; 128], Vec<u8>)> {
    let mut reader = ImageReader::with_format(io::Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if image.width() != image.height() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a square PNG tray icon",
        ));
    }
    let mut bgra = image
        .resize_exact(32, 32, FilterType::Lanczos3)
        .into_rgba8()
        .into_raw();
    let mut mask = [0; 128];
    for (index, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel.swap(0, 2);
        if pixel[3] == 0 {
            mask[index / 8] |= 0x80 >> (index % 8);
            pixel.fill(0);
        }
    }
    Ok((mask, bgra))
}
