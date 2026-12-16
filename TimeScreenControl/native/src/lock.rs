use super::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, WindowsAndMessaging::*},
};
pub unsafe fn font(size: i32, weight: i32, name: &str) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        win::wide(name).as_ptr(),
    )
}
pub struct Graphics(usize);
impl Graphics {
    pub unsafe fn start() -> Self {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        GdiplusStartup(&mut token, &input, std::ptr::null_mut());
        Self(token)
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(self.0) }
        }
    }
}
unsafe fn glass(dc: HDC, r: RECT, primary: bool, down: bool, focus: bool) {
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let (w, h) = (r.right - 3, r.bottom - 6);
    let mut path = null_mut();
    GdipCreatePath(FillModeWinding, &mut path);
    for (x, y, angle) in [
        (1, 1, 180.),
        (w - 21, 1, 270.),
        (w - 21, h - 21, 0.),
        (1, h - 21, 90.),
    ] {
        GdipAddPathArcI(path, x, y, 22, 22, angle, 90.);
    }
    GdipClosePathFigure(path);
    if !down {
        GdipSetClipPath(g, path, CombineModeExclude);
        for (dy, alpha) in [
            (5., 0x22010a18),
            (4., 0x37010a18),
            (3., 0x68010a18),
            (2., 0x85010a18),
        ] {
            let mut brush = null_mut();
            GdipCreateSolidFill(alpha, &mut brush);
            GdipTranslateWorldTransform(g, 0., dy, MatrixOrderPrepend);
            GdipFillPath(g, brush.cast(), path);
            GdipResetWorldTransform(g);
            GdipDeleteBrush(brush.cast());
        }
        GdipResetClip(g);
    } else {
        GdipTranslateWorldTransform(g, 0., 3., MatrixOrderPrepend);
    }
    let (top, bottom) = match (down, primary, focus) {
        (true, _, _) => (0xe0081d37, 0xc3406b96),
        (_, true, _) => (0xf766baff, 0xe22449db),
        (_, _, true) => (0xdc669ad1, 0xc520487e),
        _ => (0xb5446995, 0xd0051830),
    };
    let mut fill = null_mut();
    let rect = Rect {
        X: 0,
        Y: 0,
        Width: w,
        Height: h + 2,
    };
    GdipCreateLineBrushFromRectI(
        &rect,
        top,
        bottom,
        LinearGradientModeVertical,
        WrapModeTileFlipY,
        &mut fill,
    );
    GdipFillPath(g, fill.cast(), path);
    GdipDeleteBrush(fill.cast());
    let mut pen = null_mut();
    GdipCreatePen1(
        if focus { 0xffb1efff } else { 0x77c0e0ff },
        if focus { 1.8 } else { 1.0 },
        UnitPixel,
        &mut pen,
    );
    GdipDrawPath(g, pen, path);
    GdipDeletePen(pen);
    if !down {
        GdipCreatePen1(0x99ffffff, 1., UnitPixel, &mut pen);
        GdipDrawLineI(g, pen, 12, 1, w - 10, 1);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}
pub unsafe fn button(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let id = d.CtlID;
    let mut r = d.rcItem;
    let down = d.itemState & ODS_SELECTED != 0;
    background::under_button(d.hwndItem, dc, r);
    glass(
        dc,
        r,
        id == 5,
        down,
        d.itemState & (ODS_FOCUS | ODS_HOTLIGHT) != 0,
    );
    r.bottom -= 5;
    if down {
        r.top += 3;
        r.bottom += 3
    }
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, 0xffffff);
    let glyph = match id {
        5 => "\u{e72a}",
        6 => "\u{ea18}",
        7 => "\u{e77b}",
        9 => "\u{e708}",
        10 => "\u{e777}",
        11 => "\u{e7e8}",
        12 => "\u{e8ac}",
        _ => "",
    };
    let icon = font(18, 400, "Segoe MDL2 Assets");
    let text = font(if r.right < 160 { 13 } else { 15 }, 600, "Segoe UI");
    let old = SelectObject(dc, icon);
    let mut label = [0u16; 128];
    let n = GetWindowTextW(d.hwndItem, label.as_mut_ptr(), 128);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX;
    let mut measure = r;
    SelectObject(dc, text);
    DrawTextW(dc, label.as_ptr(), n, &mut measure, flags | DT_CALCRECT);
    let width = measure.right - measure.left;
    let start = ((r.right - width - 27) / 2).max(3);
    SelectObject(dc, icon);
    let mut ir = RECT {
        left: start,
        right: start + 21,
        ..r
    };
    DrawTextW(dc, win::wide(glyph).as_ptr(), -1, &mut ir, flags);
    SelectObject(dc, text);
    r.left = start + 27;
    r.right = r.left + width + 1;
    let mut shadow = r;
    shadow.top += 1;
    shadow.bottom += 1;
    SetTextColor(dc, 0x391b0a);
    DrawTextW(dc, label.as_ptr(), n, &mut shadow, flags);
    SetTextColor(dc, 0xffffff);
    DrawTextW(dc, label.as_ptr(), n, &mut r, flags);
    SelectObject(dc, old);
    DeleteObject(icon);
    DeleteObject(text);
}
pub unsafe fn layout(h: HWND) {
    let a = background::screen(h);
    let x = (a.left + a.right) / 2;
    let y = (a.top + a.bottom) / 2;
    let bottom = a.bottom - 60;
    let compact = a.right - a.left < 960;
    let user_y = if a.right - a.left < 835 {
        a.top + 14
    } else {
        bottom
    };
    let bw = if compact { 116 } else { 145 };
    let offset = if compact { 12 } else { 24 };
    let rows = [
        (1, x - 208, y - 112, 416, 58),
        (2, x - 204, y - 147, 408, 26),
        (3, x - 202, y - 54, 404, 26),
        (4, x - 143, y - 13, 286, 28),
        (5, x - 184, y + 36, 178, 44),
        (6, x + 6, y + 36, 178, 44),
        (8, x - 211, y + 101, 422, 51),
        (7, a.left + offset, user_y, 240, 44),
        (
            12,
            a.left + offset + 250,
            user_y,
            if compact { 162 } else { 190 },
            44,
        ),
        (9, a.right - offset - 3 * bw - 16, bottom, bw, 44),
        (10, a.right - offset - 2 * bw - 8, bottom, bw, 44),
        (11, a.right - offset - bw, bottom, bw, 44),
    ];
    for (id, left, top, w, height) in rows {
        let child = GetDlgItem(h, id);
        if child.is_null() {
            continue;
        }
        MoveWindow(child, left, top, w, height, 1);
        if id == 4 {
            let region = CreateRoundRectRgn(0, 0, w + 1, height + 1, 19, 19);
            if SetWindowRgn(child, region, 1) == 0 {
                DeleteObject(region);
            }
        }
    }
}
pub fn info(id: i32) -> (&'static str, &'static str) {
    match id {
        5 => ("Ещё 10 минут", ""),
        6 => ("Через UAC", ""),
        7 => ("Сменить пользователя", "Открываем экран входа Windows…"),
        12 => ("Отключить сеанс", "Переходим к выбору пользователей…"),
        9 => ("Сон", ""),
        10 => ("Перезапуск", ""),
        11 => ("Выключить", ""),
        _ => ("", ""),
    }
}
