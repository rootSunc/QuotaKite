use objc2::rc::{Retained, autoreleasepool};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSPoint, NSRect, NSSize, NSString};
use qk_core::{model::Level, panel::Panel};
use std::cell::{OnceCell, RefCell};
use std::io::{self, Write};
use std::time::Instant;

struct State {
    panel: RefCell<Option<Retained<NSPanel>>>,
    data: Panel,
    controls: bool,
    chart: OnceCell<Retained<NSImage>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements. Only AppKit invokes these
    // target actions, on the main thread with the registered button as sender.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Controller;

    impl Controller {
        #[unsafe(method(toggle:))]
        fn toggle(&self, sender: &NSButton) {
            if let Some(panel) = self.ivars().panel.take() {
                panel.orderOut(None);
                return;
            }
            let panel = self.panel();
            if let Some(window) = sender.window() {
                let frame = window.frame();
                let mut x = frame.origin.x + frame.size.width * 0.5 - 180.;
                if let Some(screen) = window.screen() {
                    let bounds = screen.visibleFrame();
                    x = x.min(bounds.origin.x + bounds.size.width - 368.).max(bounds.origin.x + 8.);
                }
                panel.setFrameOrigin(NSPoint::new(x, frame.origin.y - panel.frame().size.height - 4.));
            }
            panel.orderFrontRegardless();
            self.ivars().panel.replace(Some(panel));
        }

        #[unsafe(method(expand:))]
        fn expand(&self, sender: &NSButton) {
            let tag = sender.tag();
            if let Some(view) = sender.window().and_then(|w| w.contentView()).and_then(|v| v.viewWithTag(tag - 1)) {
                let was_hidden = view.isHidden();
                view.setHidden(!was_hidden);
                let row = &self.ivars().data.rows[(tag / 2 - 1) as usize];
                sender.setTitle(&NSString::from_str(&row.title(was_hidden)));
            }
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _: &NSButton) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// Keep one bitmap for the lifetime of the snapshot.
fn chart(bars: [u8; 14]) -> Retained<NSImage> {
    let size = NSSize::new(320., 44.);
    // SAFETY: AppKit allocates the backing store. The RGBA format has four
    // eight-bit components, with a row stride chosen by AppKit.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), 640, 88, 8, 4,
            true, false, NSDeviceRGBColorSpace, 0, 0)
    }.unwrap();
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap).unwrap();
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    NSColor::controlAccentColor().setFill();
    for (i, height) in bars.into_iter().enumerate() {
        let bar = rect(i as f64 * 46., 0., 38., f64::from(height) * 2.);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bar, 6., 6.).fill();
    }
    NSGraphicsContext::restoreGraphicsState_class();
    bitmap.setSize(size);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&bitmap);
    image
}

impl Controller {
    fn panel(&self) -> Retained<NSPanel> {
        let mtm = self.mtm();
        let state = self.ivars();
        let data = &state.data;
        let h = f64::from(data.height());
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0., 0., 360., h),
            NSWindowStyleMask::NonactivatingPanel | NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: the controller owns the only persistent strong reference.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setFloatingPanel(true);
        panel.setHasShadow(true);
        panel.setHidesOnDeactivate(false);
        let view = panel.contentView().unwrap();

        let label = |text: &str, x, y, w, bold| {
            let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            field.setFrame(rect(x, y, w, 20.));
            let font = if bold {
                NSFont::boldSystemFontOfSize(13.)
            } else {
                NSFont::systemFontOfSize(12.)
            };
            field.setFont(Some(&font));
            view.addSubview(&field);
            field
        };
        let button = |text: &str, frame, action| {
            let button = NSButton::initWithFrame(NSButton::alloc(mtm), frame);
            button.setTitle(&NSString::from_str(text));
            button.setBordered(false);
            // SAFETY: both selectors below are defined on this controller.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(action));
            }
            view.addSubview(&button);
            button
        };
        label(data.labels.title, 18., h - 34., 250., true);
        button(data.labels.quit, rect(284., h - 38., 62., 28.), sel!(quit:));
        if data.rows.is_empty() {
            label(data.labels.empty, 18., 18., 300., false);
            return panel;
        }
        for (i, row) in data.rows.iter().enumerate() {
            let bytes = row.icon();
            let y = h - 64. - i as f64 * f64::from(data.stride());
            let image =
                NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)).unwrap();
            image.setSize(NSSize::new(22., 22.));
            let icon = NSImageView::imageViewWithImage(&image, mtm);
            icon.setFrame(rect(18., y, 22., 22.));
            view.addSubview(&icon);
            let tag = 2 * i as isize + 1;
            button(
                &row.title(false),
                rect(43., y - 3., 134., 28.),
                sel!(expand:),
            )
            .setTag(tag + 1);
            let value = label(&row.value, 300., y - 1., 54., true);
            match row.level {
                Level::High => value.setTextColor(Some(&NSColor::systemOrangeColor())),
                Level::Critical => value.setTextColor(Some(&NSColor::systemRedColor())),
                Level::Normal => {}
            }
            let details = label(&row.detail, 22., y - 21., 330., false);
            details.setTag(tag);
            details.setTextColor(Some(&NSColor::secondaryLabelColor()));
            details.setHidden(true);
        }
        if !data.show_usage {
            return panel;
        }
        label(data.labels.usage, 18., 78., 310., false)
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
        if !state.controls {
            let image = state.chart.get_or_init(|| chart(data.bars));
            let graph = NSImageView::imageViewWithImage(image, mtm);
            graph.setFrame(rect(20., 20., 320., 44.));
            view.addSubview(&graph);
            return panel;
        }
        for (i, height) in data.bars.into_iter().enumerate() {
            let bar = NSBox::initWithFrame(
                NSBox::alloc(mtm),
                rect(20. + 23. * i as f64, 20., 19., height as f64),
            );
            bar.setBoxType(NSBoxType::Custom);
            bar.setTitlePosition(NSTitlePosition::NoTitle);
            bar.setBorderWidth(0.);
            bar.setCornerRadius(3.);
            bar.setFillColor(&NSColor::controlAccentColor());
            view.addSubview(&bar);
        }
        panel
    }

    fn probe(&self) {
        println!("ready");
        io::stdout().flush().unwrap();
        for line in io::stdin().lines() {
            let command = line.unwrap();
            if command == "exit" {
                break;
            }
            if let Some(path) = command.strip_prefix("load ") {
                let root = std::path::PathBuf::from(path);
                std::thread::spawn(move || {
                    use qk_core::tokens::{Scanner, Stats};
                    let mut scanner = Scanner::new("2026-12-25".parse().unwrap());
                    loop {
                        scanner.scan(&root, &mut Stats::default()).unwrap();
                    }
                });
                println!("loading");
                io::stdout().flush().unwrap();
                continue;
            }
            autoreleasepool(|_| {
                let start = Instant::now();
                let panel = self.panel();
                panel.display();
                let elapsed = start.elapsed().as_nanos();
                if !self.ivars().data.rows.is_empty() {
                    let detail = panel.contentView().unwrap().viewWithTag(1).unwrap();
                    assert!(detail.isHidden());
                    if command == "hold" {
                        let toggle = panel
                            .contentView()
                            .unwrap()
                            .viewWithTag(2)
                            .unwrap()
                            .downcast::<NSButton>()
                            .unwrap();
                        unsafe { toggle.performClick(None) };
                        assert!(!detail.isHidden());
                        unsafe { toggle.performClick(None) };
                        assert!(detail.isHidden());
                    }
                }
                if command == "hold" {
                    self.ivars().panel.replace(Some(panel));
                }
                println!("{elapsed}");
                io::stdout().flush().unwrap();
            });
        }
    }
}

pub fn run() -> io::Result<()> {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let flag = |name| std::env::args().any(|a| a == name);
    let state = State {
        panel: RefCell::new(None),
        data: Panel::from_args()?,
        controls: flag("--controls"),
        chart: OnceCell::new(),
    };
    let object = Controller::alloc(mtm).set_ivars(state);
    // SAFETY: the superclass initializer returns a retained object.
    let controller: Retained<Controller> = unsafe { msg_send![super(object), init] };
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let button = item.button(mtm).unwrap();
    button.setTitle(&NSString::from_str(&controller.ivars().data.status_title()));
    // SAFETY: the target lives through the entire event loop.
    unsafe {
        button.setTarget(Some(&controller));
        button.setAction(Some(sel!(toggle:)));
    }
    if flag("--probe") {
        app.finishLaunching();
        controller.probe();
    } else {
        app.run();
    }
    NSStatusBar::systemStatusBar().removeStatusItem(&item);
    Ok(())
}
