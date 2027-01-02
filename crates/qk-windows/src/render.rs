//! GDI+ drawing in 96 DPI units. All native objects are owned by the UI thread.
use qk_desktop::{
    Color, Desktop, Draw, Frame, Platform, Provider, Rect, Status, Weight, now, rect,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_core::{IUnknown, Interface};
use windows_sys::{
    Win32::{
        Graphics::{Gdi::HDC, GdiPlus as gp},
        UI::{Shell::SHCreateMemStream, WindowsAndMessaging::HICON},
    },
    core::GUID,
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn check(result: gp::Status) -> io::Result<()> {
    if result == gp::Ok {
        Ok(())
    } else {
        Err(io::Error::other(format!("GDI+ status {result}")))
    }
}
pub struct Session(usize);
impl Session {
    pub fn start() -> io::Result<Self> {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        unsafe {
            check(gp::GdiplusStartup(&mut token, &input, null_mut()))?;
        }
        Ok(Self(token))
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) }
    }
}
fn rgba(c: Color, dark: bool, alpha: f64) -> u32 {
    use Color::*;
    let (a, b) = match c {
        Primary => (0x1c1c1e, 0xf0f0f2),
        Secondary => (0x5c5c62, 0xacacb2),
        Detail | Disabled => (0x707076, 0x8e8e94),
        Background => (0xf7f7f8, 0x272729),
        Separator => (0xe0e0e3, 0x3c3c3f),
        Track => (0xe0e0e4, 0x404043),
        Accent | Blue => (0x007aff, 0x007aff),
        Green => (0x30be5a, 0x30be5a),
        Red => (0xff453a, 0xff453a),
        Purple => (0xaf52de, 0xaf52de),
        Orange => (0xff9500, 0xff9500),
        Gray => (0x8e8e93, 0x8e8e93),
        Black => (0, 0),
        White => (0xffffff, 0xffffff),
    };
    (if dark { b } else { a }) | (((255. * alpha).round() as u32) << 24)
}
fn readable(a: u32, b: u32) -> u32 {
    [0, 8, 16].iter().fold(0xff000000, |out, &i| {
        let x = ((a >> i) & 255) as f64;
        let y = ((b >> i) & 255) as f64;
        out | (((x + (y - x) * 0.38) as u32) << i)
    })
}
fn glyph(name: &str) -> &'static str {
    match name {
        "xmark.circle.fill" => "\u{e711}",
        "slider.horizontal.3" => "\u{e713}",
        "person.2" => "\u{e716}",
        "arrow.triangle.2.circlepath" => "\u{e895}",
        "puzzlepiece.extension" => "\u{e71b}",
        "globe" => "\u{e774}",
        "power" => "\u{e7e8}",
        "chart.bar.fill" => "\u{e9d2}",
        "arrow.down.circle" => "\u{e896}",
        "plus" => "\u{e710}",
        "terminal" => "\u{e756}",
        "checkmark" => "\u{e73e}",
        "chevron.up" => "\u{e70e}",
        "chevron.down" => "\u{e70d}",
        "chevron.left" => "\u{e76b}",
        "chevron.right" => "\u{e76c}",
        "arrow.clockwise" => "\u{e72c}",
        _ => "",
    }
}
fn area(r: Rect) -> gp::RectF {
    gp::RectF {
        X: r.x as _,
        Y: r.y as _,
        Width: r.w as _,
        Height: r.h as _,
    }
}
fn logo() -> &'static [u8] {
    let data = include_bytes!("../../../windows/Resources/QuotaKite.ico");
    let index = 6 + 16 * (data[4] as usize - 1);
    let read = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let offset = read(index + 12);
    &data[offset..offset + read(index + 8)]
}
struct Picture {
    img: *mut gp::GpBitmap,
    _stream: Option<IUnknown>,
}
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDisposeImage(self.img.cast());
        }
    }
}
impl Picture {
    fn png(data: &[u8]) -> io::Result<Self> {
        // SAFETY: the retained IStream must outlive the decoded image.
        unsafe {
            let stream = SHCreateMemStream(data.as_ptr(), data.len() as u32);
            if stream.is_null() {
                return Err(io::ErrorKind::OutOfMemory.into());
            }
            let stream = IUnknown::from_raw(stream);
            let mut img = null_mut();
            check(gp::GdipCreateBitmapFromStream(stream.as_raw(), &mut img))?;
            Ok(Self {
                img,
                _stream: Some(stream),
            })
        }
    }
}
pub struct Bitmap {
    image: Picture,
    g: *mut gp::GpGraphics,
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDeleteGraphics(self.g);
        }
    }
}
impl Bitmap {
    pub fn new(width: i32, height: i32, scale: f64) -> io::Result<Self> {
        let mut img = null_mut();
        let mut g = null_mut();
        unsafe {
            // PixelFormat32bppPARGB with storage allocated by GDI+.
            check(gp::GdipCreateBitmapFromScan0(
                width,
                height,
                0,
                0x000e200b,
                null(),
                &mut img,
            ))?;
            let image = Picture { img, _stream: None };
            check(gp::GdipGetImageGraphicsContext(img.cast(), &mut g))?;
            gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias);
            gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetModeHighQuality);
            gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBicubic);
            gp::GdipSetTextRenderingHint(g, gp::TextRenderingHintAntiAliasGridFit);
            gp::GdipScaleWorldTransform(g, scale as _, scale as _, gp::MatrixOrderPrepend);
            Ok(Self { image, g })
        }
    }
    fn save(&self, file: &Path) -> io::Result<()> {
        const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        let path = wide(&file.to_string_lossy());
        unsafe {
            check(gp::GdipSaveImageToFile(
                self.image.img.cast(),
                path.as_ptr(),
                &PNG,
                null(),
            ))
        }
    }
    pub fn display(&self, dc: HDC) {
        unsafe {
            let mut g = null_mut();
            if gp::GdipCreateFromHDC(dc, &mut g) == gp::Ok {
                gp::GdipDrawImageI(g, self.image.img.cast(), 0, 0);
                gp::GdipDeleteGraphics(g);
            }
        }
    }
    pub fn icon(&self) -> io::Result<HICON> {
        let mut result = null_mut();
        unsafe {
            check(gp::GdipCreateHICONFromBitmap(self.image.img, &mut result))?;
        }
        Ok(result)
    }
    fn draw(&self, img: &Picture, r: Rect) {
        unsafe {
            gp::GdipDrawImageRect(
                self.g,
                img.img.cast(),
                r.x as _,
                r.y as _,
                r.w as _,
                r.h as _,
            );
        }
    }
    fn fill(&self, r: Rect, radius: f64, color: u32, end: Option<u32>) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let mut brush: *mut gp::GpBrush = null_mut();
        let mut path = null_mut();
        let a = area(r);
        unsafe {
            if let Some(end) = end {
                gp::GdipCreateLineBrushFromRect(
                    &a,
                    color,
                    end,
                    gp::LinearGradientModeHorizontal,
                    gp::WrapModeTileFlipX,
                    (&mut brush as *mut *mut gp::GpBrush).cast(),
                );
            } else {
                gp::GdipCreateSolidFill(color, (&mut brush as *mut *mut gp::GpBrush).cast());
            }
            let side = (radius * 2.).min(r.w).min(r.h) as f32;
            if side < 0.5 {
                gp::GdipFillRectangle(self.g, brush, a.X, a.Y, a.Width, a.Height);
            } else {
                gp::GdipCreatePath(gp::FillModeAlternate, &mut path);
                for (dx, dy, angle) in [
                    (0., 0., 180.),
                    (a.Width - side, 0., 270.),
                    (a.Width - side, a.Height - side, 0.),
                    (0., a.Height - side, 90.),
                ] {
                    gp::GdipAddPathArc(path, a.X + dx, a.Y + dy, side, side, angle, 90.);
                }
                gp::GdipClosePathFigure(path);
                gp::GdipFillPath(self.g, brush, path);
                gp::GdipDeletePath(path);
            }
            gp::GdipDeleteBrush(brush);
        }
    }
}
type FontMap = HashMap<(u64, bool, bool, bool), *mut gp::GpFont>;
pub struct Renderer {
    metrics: Bitmap,
    fonts: RefCell<FontMap>,
    icons: RefCell<HashMap<Option<Provider>, Picture>>,
    layout: *mut gp::GpStringFormat,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            for &font in self.fonts.get_mut().values() {
                gp::GdipDeleteFont(font);
            }
            gp::GdipDeleteStringFormat(self.layout);
        }
    }
}
impl Renderer {
    pub fn new() -> io::Result<Self> {
        let metrics = Bitmap::new(1, 1, 1.)?;
        let mut layout = null_mut();
        unsafe {
            check(gp::GdipStringFormatGetGenericTypographic(&mut layout))?;
            gp::GdipSetStringFormatFlags(
                layout,
                gp::StringFormatFlagsNoWrap | gp::StringFormatFlagsMeasureTrailingSpaces,
            );
            gp::GdipSetStringFormatTrimming(layout, gp::StringTrimmingEllipsisCharacter);
        }
        Ok(Self {
            metrics,
            fonts: RefCell::default(),
            icons: RefCell::default(),
            layout,
        })
    }
    fn font(&self, size: f64, bold: bool, zh: bool, symbol: bool) -> *mut gp::GpFont {
        let mut fonts = self.fonts.borrow_mut();
        *fonts
            .entry((size.to_bits(), bold, zh, symbol))
            .or_insert_with(|| unsafe {
                let name = if symbol {
                    "Segoe MDL2 Assets"
                } else if zh {
                    "Microsoft YaHei UI"
                } else if bold {
                    "Segoe UI Semibold"
                } else {
                    "Segoe UI"
                };
                let mut family = null_mut();
                if gp::GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family)
                    != gp::Ok
                {
                    gp::GdipGetGenericFontFamilySansSerif(&mut family);
                }
                let mut font = null_mut();
                gp::GdipCreateFont(
                    family,
                    size as _,
                    i32::from(zh && bold),
                    gp::UnitPixel,
                    &mut font,
                );
                gp::GdipDeleteFontFamily(family);
                font
            })
    }
    fn size(&self, font: *mut gp::GpFont, text: &[u16]) -> gp::RectF {
        let mut result = gp::RectF::default();
        unsafe {
            gp::GdipMeasureString(
                self.metrics.g,
                text.as_ptr(),
                -1,
                font,
                &area(rect(0., 0., 1000., 100.)),
                self.layout,
                &mut result,
                null_mut(),
                null_mut(),
            );
        }
        result
    }
    pub fn measure(&self, zh: bool) -> impl Fn(&str, f64, Weight) -> f64 + '_ {
        move |s, n, w| {
            self.size(self.font(n, w != Weight::Regular, zh, false), &wide(s))
                .Width as f64
        }
    }
    fn text(&self, b: &Bitmap, r: Rect, s: &str, font: *mut gp::GpFont, color: u32, center: bool) {
        let s = wide(s);
        let natural = self.size(font, &s);
        let mut a = area(r);
        if center {
            a.X += (a.Width - natural.Width) * 0.5;
            a.Y += (a.Height - natural.Height) * 0.5;
            a.Width = natural.Width + 2.;
        } else if a.Width >= natural.Width - 0.01 {
            a.Width += 2.;
        }
        a.Height = natural.Height + 2.;
        unsafe {
            let mut brush = null_mut();
            gp::GdipCreateSolidFill(color, &mut brush);
            gp::GdipDrawString(b.g, s.as_ptr(), -1, font, &a, self.layout, brush.cast());
            gp::GdipDeleteBrush(brush.cast());
        }
    }
    fn picture(&self, b: &Bitmap, r: Rect, p: Option<Provider>) -> io::Result<()> {
        let mut icons = self.icons.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(slot) = icons.entry(p) {
            slot.insert(Picture::png(p.map_or_else(logo, Provider::icon))?);
        }
        b.draw(&icons[&p], r);
        Ok(())
    }
    pub fn render(&self, f: &Frame, scale: f64, dark: bool, zh: bool) -> io::Result<Bitmap> {
        let col = |c| rgba(c, dark, 1.);
        let b = Bitmap::new(
            (f.width * scale).round() as i32,
            (f.height * scale).round() as i32,
            scale,
        )?;
        unsafe {
            gp::GdipGraphicsClear(b.g, col(Color::Background));
        }
        for item in &f.items {
            match item {
                Draw::Fill(r, radius, c, alpha) => {
                    b.fill(*r, *radius, rgba(*c, dark, *alpha), None)
                }
                Draw::Gradient(r, c, alpha) => b.fill(
                    *r,
                    2.5,
                    rgba(*c, dark, *alpha * 0.7),
                    Some(rgba(*c, dark, *alpha)),
                ),
                Draw::Image(r, p) => self.picture(&b, *r, *p)?,
                Draw::Text(r, s, n, w, c, blend) => self.text(
                    &b,
                    *r,
                    s,
                    self.font(*n, *w != Weight::Regular, zh, false),
                    if *blend {
                        readable(col(*c), col(Color::Primary))
                    } else {
                        col(*c)
                    },
                    false,
                ),
                Draw::Symbol(r, name, n, c) => self.text(
                    &b,
                    *r,
                    glyph(name),
                    self.font(*n, false, false, true),
                    col(*c),
                    true,
                ),
                Draw::Clip(r) => unsafe {
                    gp::GdipSetClipRect(
                        b.g,
                        r.x as _,
                        r.y as _,
                        r.w as _,
                        r.h as _,
                        gp::CombineModeReplace,
                    );
                },
                Draw::EndClip => unsafe {
                    gp::GdipResetClip(b.g);
                },
            }
        }
        Ok(b)
    }
    pub fn tray(&self, d: &Desktop, size: i32, dark: bool, update: bool) -> io::Result<Bitmap> {
        let b = Bitmap::new(size, size, 1.)?;
        let rows = d.rows(now());
        let status = Status::new(&rows, now());
        let count = status.visible.len() as i32;
        let n = size as f64;
        if count == 0 {
            self.picture(&b, rect(0., 0., n, n), None)?
        } else {
            let gap = (size / 12).max(1);
            let width = ((size - gap * (count - 1)) / count).clamp(2, (size / 5).max(3));
            let left = (size - width * count - gap * (count - 1)) / 2;
            for (i, &(_, used)) in status.visible.iter().enumerate() {
                let x = (left + i as i32 * (width + gap)) as f64;
                let c = if used >= 95 {
                    0xffff453a
                } else if used >= 80 {
                    0xffff9500
                } else if dark {
                    0xffffffff
                } else {
                    0xff202022
                };
                let bar = rect(x, 0., width as _, n);
                b.fill(bar, width as f64 / 3., (c & 0xffffff) | 0x5a000000, None);
                if used > 0 {
                    let h = (n * used.min(100) as f64 / 100.).max(n / 8.);
                    unsafe {
                        gp::GdipSetClipRect(
                            b.g,
                            x as _,
                            (n - h) as _,
                            width as _,
                            h as _,
                            gp::CombineModeReplace,
                        );
                    }
                    b.fill(bar, width as f64 / 3., c, None);
                    unsafe {
                        gp::GdipResetClip(b.g);
                    }
                }
            }
        }
        if update {
            let r = rect(n * 0.56, 0., n * 0.44, n * 0.44);
            unsafe {
                gp::GdipSetCompositingMode(b.g, gp::CompositingModeSourceCopy);
            }
            b.fill(r.inset(-n / 14., -n / 14.), n, 0, None);
            unsafe {
                gp::GdipSetCompositingMode(b.g, gp::CompositingModeSourceOver);
            }
            b.fill(r, n, 0xff2896ff, None);
        }
        Ok(b)
    }
    pub fn export(&self, d: &Desktop, folder: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let at = now();
        let empty = Desktop::demo(Platform::Windows, d.zh(), true, at);
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            for (name, v) in d
                .exports()
                .into_iter()
                .chain([("empty".into(), Default::default())])
            {
                let data = if name == "empty" { &empty } else { d };
                let frame = data.frame(&v, at, f64::INFINITY, &self.measure(d.zh()));
                self.render(&frame, 2., dark, d.zh())?
                    .save(&folder.join(format!("{name}-{theme}.png")))?;
            }
            for n in [16, 32] {
                let b = Bitmap::new(3 * n, 3 * n / 2, 1.)?;
                unsafe {
                    gp::GdipGraphicsClear(b.g, if dark { 0xff202020 } else { 0xffeeeeee });
                }
                for (update, x) in [(false, n / 4), (true, n * 7 / 4)] {
                    b.draw(
                        &self.tray(d, n, dark, update)?.image,
                        rect(x as _, (n / 4) as _, n as _, n as _),
                    );
                }
                b.save(&folder.join(format!("tray-{n}-{theme}.png")))?;
            }
        }
        Ok(())
    }
}
