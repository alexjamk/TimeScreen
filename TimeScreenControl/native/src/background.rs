use super::*;
use std::ptr::{null, null_mut};
use std::result::Result::Ok;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
};
struct Image(*mut GpImage, usize);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0);
            GdiplusShutdown(self.1);
        }
    }
}
impl Image {
    unsafe fn open(path: &[u16]) -> Result<Self> {
        let mut token = 0;
        let mut image = null_mut();
        let opts = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        ensure!(GdiplusStartup(&mut token, &opts, null_mut()) == 0, "GDI+");
        if GdipLoadImageFromFile(path.as_ptr(), &mut image) != 0 {
            GdiplusShutdown(token);
            anyhow::bail!("Не удалось прочитать изображение")
        }
        Ok(Self(image, token))
    }
}
pub unsafe fn choose(h: HWND) -> Result<()> {
    let path = dir().join("lock_background.jpg");
    let mut file = [0u16; 32768];
    let filter = win::wide("Изображения\0*.jpg;*.jpeg;*.png;*.bmp\0");
    let mut o = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as _,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if GetOpenFileNameW(&mut o) == 0 {
        return Ok(());
    }
    let im = Image::open(&file)?;
    let tmp = dir().join(format!("{}.jpg", uuid::Uuid::new_v4()));
    let jpeg = windows_sys::core::GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
    ensure!(
        GdipSaveImageToFile(
            im.0,
            win::wide(&tmp.to_string_lossy()).as_ptr(),
            &jpeg,
            null()
        ) == 0,
        "Ошибка сохранения фото"
    );
    drop(im);
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub unsafe fn screen(h: HWND) -> RECT {
    if GetWindowLongW(h, GWL_USERDATA) == 4 {
        let mut rect = RECT::default();
        GetClientRect(h, &mut rect);
        return rect;
    }
    let left = -GetSystemMetrics(SM_XVIRTUALSCREEN);
    let top = -GetSystemMetrics(SM_YVIRTUALSCREEN);
    RECT {
        left,
        top,
        right: left + GetSystemMetrics(0),
        bottom: top + GetSystemMetrics(1),
    }
}
pub const CARD: u32 = 0x392416;
struct Cache {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    w: i32,
    h: i32,
}
impl Drop for Cache {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
thread_local! {static WALL:std::cell::RefCell<Option<Cache>>=const{std::cell::RefCell::new(None)};}
pub fn reset() {
    WALL.with(|c| *c.borrow_mut() = None)
}
fn wallpaper() -> Option<std::path::PathBuf> {
    let app = std::env::current_exe().ok()?;
    let root = app.parent()?;
    [
        root.join("aurora.png"),
        root.join("../aurora.png"),
        root.join("../../assets/aurora.png"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}
unsafe fn draw(h: HWND, dc: HDC, w: i32, height: i32) {
    let base = CreateSolidBrush(CARD);
    FillRect(
        dc,
        &RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: height,
        },
        base,
    );
    let area = screen(h);
    let custom = dir().join("lock_background.jpg");
    let im = if GetWindowLongW(h, GWL_USERDATA) != 4 && custom.is_file() {
        Image::open(&win::wide(&custom.to_string_lossy())).ok()
    } else {
        None
    }
    .or_else(|| Image::open(&win::wide(&wallpaper()?.to_string_lossy())).ok());
    if let Some(im) = im {
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 {
            let (mut iw, mut ih) = (0, 0);
            GdipGetImageWidth(im.0, &mut iw);
            GdipGetImageHeight(im.0, &mut ih);
            if iw > 0 && ih > 0 {
                let paint = |r: RECT| {
                    let rw = r.right - r.left;
                    let rh = r.bottom - r.top;
                    let scale = (rw as f64 / iw as f64).max(rh as f64 / ih as f64);
                    let dw = (scale * iw as f64).ceil() as i32;
                    let dh = (scale * ih as f64).ceil() as i32;
                    GdipSetClipRectI(g, r.left, r.top, rw, rh, CombineModeReplace);
                    GdipDrawImageRectI(
                        g,
                        im.0,
                        r.left + (rw - dw) / 2,
                        r.top + (rh - dh) / 2,
                        dw,
                        dh,
                    );
                };
                if w != area.right - area.left || height != area.bottom - area.top {
                    paint(RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: height,
                    })
                }
                paint(area);
            }
            GdipDeleteGraphics(g);
        }
    }
    let x = (area.left + area.right) / 2;
    let y = (area.top + area.bottom) / 2;
    frost(dc, x, y);
    DeleteObject(base);
}
unsafe fn rounded(x: i32, y: i32, w: i32, h: i32, r: i32) -> *mut GpPath {
    let mut path = null_mut();
    GdipCreatePath(FillModeWinding, &mut path);
    for (dx, dy, angle) in [
        (0, 0, 180.),
        (w - r, 0, 270.),
        (w - r, h - r, 0.),
        (0, h - r, 90.),
    ] {
        GdipAddPathArcI(path, x + dx, y + dy, r, r, angle, 90.);
    }
    GdipClosePathFigure(path);
    path
}
// Only sample the cached wallpaper. The desktop and child windows are never captured.
unsafe fn frost(dc: HDC, x: i32, y: i32) {
    let mut small = null_mut();
    let mut source = null_mut();
    if GdipCreateFromHDC(dc, &mut source) != 0 {
        return;
    }
    if GdipCreateBitmapFromGraphics(40, 31, source, &mut small) != 0 {
        GdipDeleteGraphics(source);
        return;
    }
    GdipDeleteGraphics(source);
    let mut target = null_mut();
    if GdipGetImageGraphicsContext(small.cast(), &mut target) == 0 {
        let mut mini = null_mut();
        if GdipGetDC(target, &mut mini) == 0 {
            SetStretchBltMode(mini, HALFTONE);
            SetBrushOrgEx(mini, 0, 0, null_mut());
            StretchBlt(mini, 0, 0, 40, 31, dc, x - 240, y - 186, 480, 372, SRCCOPY);
            GdipReleaseDC(target, mini);
        }
        GdipDeleteGraphics(target);
    }
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let panel = rounded(x - 222, y - 168, 444, 336, 48);
        GdipSetClipPath(g, panel, CombineModeReplace);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        GdipDrawImageRectI(g, small.cast(), x - 240, y - 186, 480, 372);
        GdipResetClip(g);
        let mut tint = null_mut();
        let bounds = Rect {
            X: x - 222,
            Y: y - 169,
            Width: 444,
            Height: 338,
        };
        GdipCreateLineBrushFromRectI(
            &bounds,
            0x98507092,
            0xb5061630,
            LinearGradientModeVertical,
            WrapModeTileFlipY,
            &mut tint,
        );
        GdipFillPath(g, tint.cast(), panel);
        GdipDeleteBrush(tint.cast());
        let mut pen = null_mut();
        GdipCreatePen1(0x87d7f3ff, 1.2, UnitPixel, &mut pen);
        GdipDrawPath(g, pen, panel);
        GdipDeletePen(pen);
        GdipDeletePath(panel);
        GdipDeleteGraphics(g);
    }
    GdipDisposeImage(small.cast());
}
pub const FIELD: u32 = 0x321D0C;
pub unsafe fn field(h: HWND, dc: HDC) {
    let area = screen(h);
    let x = (area.left + area.right) / 2;
    let y = (area.top + area.bottom) / 2;
    let focused = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == GetDlgItem(h, 4);
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let border = rounded(x - 183, y - 21, 366, 43, 23);
    let mut brush = null_mut();
    GdipCreateSolidFill(0xff0c1d32, &mut brush);
    GdipFillPath(g, brush.cast(), border);
    GdipDeleteBrush(brush.cast());
    let mut pen = null_mut();
    GdipCreatePen1(
        if focused { 0xff75deff } else { 0x99b9dfff },
        if focused { 1.8 } else { 1.0 },
        UnitPixel,
        &mut pen,
    );
    GdipDrawPath(g, pen, border);
    GdipDeletePen(pen);
    GdipDeletePath(border);
    GdipDeleteGraphics(g);
    let icon = lock::font(17, 400, "Segoe MDL2 Assets");
    let old = SelectObject(dc, icon);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, 0xffdb9c);
    let mut r = RECT {
        left: x - 177,
        top: y - 20,
        right: x - 146,
        bottom: y + 22,
    };
    DrawTextW(
        dc,
        win::wide("\u{e72e}").as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    SelectObject(dc, old);
    DeleteObject(icon);
}
pub unsafe fn paint(h: HWND, dc: HDC) -> bool {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let (w, height) = (r.right, r.bottom);
    if w <= 0 || height <= 0 {
        return false;
    }
    WALL.with(|slot| {
        let mut cache = slot.borrow_mut();
        if cache.as_ref().is_none_or(|c| c.w != w || c.h != height) {
            let mem = CreateCompatibleDC(dc);
            if mem.is_null() {
                return false;
            }
            let bitmap = CreateCompatibleBitmap(dc, w, height);
            if bitmap.is_null() {
                DeleteDC(mem);
                return false;
            }
            let previous = SelectObject(mem, bitmap);
            draw(h, mem, w, height);
            *cache = Some(Cache {
                dc: mem,
                bitmap,
                previous,
                w,
                h: height,
            });
        }
        BitBlt(
            dc,
            0,
            0,
            w,
            height,
            cache.as_ref().unwrap().dc,
            0,
            0,
            SRCCOPY,
        ) != 0
    })
}
pub unsafe fn under_button(child: HWND, dc: HDC, r: RECT) {
    let mut origin = POINT::default();
    MapWindowPoints(child, GetParent(child), &mut origin, 1);
    WALL.with(|slot| {
        if let Some(c) = slot.borrow().as_ref() {
            BitBlt(
                dc, 0, 0, r.right, r.bottom, c.dc, origin.x, origin.y, SRCCOPY,
            );
        }
    });
}
