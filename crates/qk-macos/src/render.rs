//! AppKit drawing stays on the main thread. The live window and PNG export
//! use precisely the same bitmap, fonts, symbols and coordinate transform.
use block2::StackBlock;
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::*;
use objc2_core_graphics::CGContext;
use objc2_foundation::{
    NSArray, NSAttributedString, NSData, NSDictionary, NSPoint, NSRect, NSSize, NSString,
};
use qk_desktop::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::{io, path::Path};

pub fn bounds(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h))
}
fn weight(w: Weight) -> f64 {
    // AppKit provides these constants on every supported version.
    unsafe {
        match w {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
            Weight::Semibold => NSFontWeightSemibold,
            Weight::Bold => NSFontWeightBold,
        }
    }
}
fn line(text: &str, size: f64, w: Weight, c: &NSColor) -> Retained<NSAttributedString> {
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, weight(w));
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    // Attribute values match the respective AppKit attribute keys.
    unsafe {
        let attrs = NSDictionary::<NSString, AnyObject>::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[&font, c, &style],
        );
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attrs),
        )
    }
}
pub fn measure(t: &str, size: f64, w: Weight) -> f64 {
    line(t, size, w, &NSColor::labelColor()).size().width
}
fn color(c: Color, dark: bool) -> Retained<NSColor> {
    use Color::*;
    match c {
        Primary => NSColor::labelColor(),
        Secondary => NSColor::labelColor().colorWithAlphaComponent(0.64),
        Detail => NSColor::labelColor().colorWithAlphaComponent(0.58),
        Track => NSColor::labelColor().colorWithAlphaComponent(0.1),
        Separator => NSColor::separatorColor(),
        Background => NSColor::colorWithWhite_alpha(if dark { 0.155 } else { 0.965 }, 1.),
        Accent => NSColor::controlAccentColor(),
        Blue => NSColor::systemBlueColor(),
        Orange => NSColor::systemOrangeColor(),
        Red => NSColor::systemRedColor(),
        Green => NSColor::systemGreenColor(),
        Purple => NSColor::systemPurpleColor(),
        White => NSColor::whiteColor(),
        Black => NSColor::blackColor(),
        Gray => NSColor::systemGrayColor(),
        Disabled => NSColor::disabledControlTextColor(),
    }
}
fn draw_image(image: &NSImage, r: Rect) {
    // Use the entire source with the flipped bitmap context.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            bounds(r),
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.,
            true,
            None,
        )
    }
}
fn bitmap(
    size: NSSize,
    scale: f64,
    srgb: bool,
    paint: impl FnOnce(),
) -> Retained<NSBitmapImageRep> {
    // AppKit allocates the backing store and chooses its own stride.
    let mut image=unsafe{NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(NSBitmapImageRep::alloc(),std::ptr::null_mut(),(size.width*scale) as isize,(size.height*scale) as isize,8,4,true,false,NSDeviceRGBColorSpace,0,0)}.unwrap();
    if srgb {
        image = image
            .bitmapImageRepByRetaggingWithColorSpace(&NSColorSpace::sRGBColorSpace())
            .unwrap();
    }
    image.setSize(size);
    let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&image).unwrap();
    let cg = ctx.CGContext();
    CGContext::translate_ctm(Some(&cg), 0., size.height);
    CGContext::scale_ctm(Some(&cg), 1., -1.);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(
        &NSGraphicsContext::graphicsContextWithCGContext_flipped(&cg, true),
    ));
    paint();
    NSGraphicsContext::restoreGraphicsState_class();
    image
}
pub fn image(b: Retained<NSBitmapImageRep>) -> Retained<NSImage> {
    let i = NSImage::initWithSize(NSImage::alloc(), b.size());
    i.addRepresentation(&b);
    i
}

#[derive(Default)]
pub struct Renderer {
    icons: RefCell<BTreeMap<Option<Provider>, Retained<NSImage>>>,
}
impl Renderer {
    fn icon(&self, p: Option<Provider>) -> Retained<NSImage> {
        let mut icons = self.icons.borrow_mut();
        icons
            .entry(p)
            .or_insert_with(|| {
                let bytes = match p {
                    Some(p) => p.icon(),
                    None => include_bytes!("../../../macos/Resources/AppIcon.icns"),
                };
                let source =
                    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)).unwrap();
                if p.is_none() {
                    return source;
                }
                image(bitmap(NSSize::new(22., 22.), 2., false, || {
                    draw_image(&source, rect(0., 0., 22., 22.))
                }))
            })
            .clone()
    }
    fn paint(&self, f: &Frame, dark: bool) {
        let col = |c| color(c, dark);
        for item in &f.items {
            match item {
                Draw::Clip(r) => {
                    NSGraphicsContext::saveGraphicsState_class();
                    NSBezierPath::clipRect(bounds(*r))
                }
                Draw::EndClip => NSGraphicsContext::restoreGraphicsState_class(),
                Draw::Image(r, p) => draw_image(&self.icon(*p), *r),
                Draw::Fill(r, radius, c, alpha) => {
                    let mut color = col(*c);
                    if *alpha != 1. {
                        color = color.colorWithAlphaComponent(*alpha)
                    }
                    color.setFill();
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                        bounds(*r),
                        *radius,
                        *radius,
                    )
                    .fill()
                }
                Draw::Gradient(r, c, alpha) => {
                    let color = col(*c);
                    if let Some(g) = NSGradient::initWithStartingColor_endingColor(
                        NSGradient::alloc(),
                        &color.colorWithAlphaComponent(0.7 * alpha),
                        &color.colorWithAlphaComponent(*alpha),
                    ) {
                        g.drawInBezierPath_angle(
                            &NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                                bounds(*r),
                                2.5,
                                2.5,
                            ),
                            0.,
                        );
                    }
                }
                Draw::Text(r, t, size, w, c, readable) => {
                    let mut color = col(*c);
                    if *readable
                        && let Some(blend) = color.blendedColorWithFraction_ofColor(
                            0.5,
                            &NSColor::labelColor().colorWithAlphaComponent(1.),
                        )
                    {
                        color = blend
                    }
                    let line = line(t, *size, *w, &color);
                    let mut area = bounds(*r);
                    area.size.height = line.size().height.ceil();
                    line.drawWithRect_options(
                        area,
                        NSStringDrawingOptions::UsesLineFragmentOrigin
                            | NSStringDrawingOptions::TruncatesLastVisibleLine,
                    );
                }
                Draw::Symbol(r, s, size, c) => {
                    let base = NSImageSymbolConfiguration::configurationWithPointSize_weight(
                        *size,
                        weight(Weight::Semibold),
                    );
                    let palette = NSImageSymbolConfiguration::configurationWithPaletteColors(
                        &NSArray::from_retained_slice(&[col(*c)]),
                    );
                    let config = base.configurationByApplyingConfiguration(&palette);
                    if let Some(i) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        &NSString::from_str(s),
                        None,
                    )
                    .and_then(|i| i.imageWithSymbolConfiguration(&config))
                    {
                        let side = i.size();
                        draw_image(
                            &i,
                            rect(
                                r.x + (r.w - side.width) / 2.,
                                r.y + (r.h - side.height) / 2.,
                                side.width,
                                side.height,
                            ),
                        );
                    }
                }
            }
        }
    }
    pub fn render(
        &self,
        f: &Frame,
        dark: bool,
        scale: f64,
        background: f64,
        padding: (f64, f64),
    ) -> Retained<NSBitmapImageRep> {
        let (x, y) = padding;
        let size = NSSize::new(f.width + 2. * x, f.height + 2. * y);
        bitmap(size, scale, true, || {
            // The predefined appearances exist on macOS 14 and later.
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            let appearance = NSAppearance::appearanceNamed(name).unwrap();
            let block = StackBlock::new(|| {
                if background > 0. {
                    color(Color::Background, dark)
                        .colorWithAlphaComponent(background)
                        .setFill();
                    NSBezierPath::bezierPathWithRect(NSRect::new(NSPoint::ZERO, size)).fill();
                }
                if padding != (0., 0.) {
                    CGContext::translate_ctm(
                        Some(&NSGraphicsContext::currentContext().unwrap().CGContext()),
                        x,
                        y,
                    );
                }
                self.paint(f, dark);
            });
            appearance.performAsCurrentDrawingAppearance(&block)
        })
    }
    pub fn export(&self, d: &Desktop, folder: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let now = now();
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            let save = |name: &str, f: &Frame, tray: bool| -> io::Result<()> {
                let b = self.render(
                    f,
                    dark,
                    if tray { 4. } else { 2. },
                    1.,
                    if tray { (8., 2.) } else { (0., 0.) },
                );
                // PNG accepts an empty properties dictionary.
                let png = unsafe {
                    b.representationUsingType_properties(
                        NSBitmapImageFileType::PNG,
                        &NSDictionary::new(),
                    )
                }
                .ok_or(io::ErrorKind::InvalidData)?;
                std::fs::write(folder.join(format!("{name}-{theme}.png")), png.to_vec())
            };
            for (name, v) in d.exports() {
                autoreleasepool(|_| {
                    save(&name, &d.frame(&v, now, f64::INFINITY, &measure), false)
                })?;
            }
            for (name, update) in [("menubar", false), ("menubar-update", true)] {
                save(name, &d.status(now, update, &measure).0, true)?;
            }
        }
        Ok(())
    }
}
