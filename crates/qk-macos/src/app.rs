use crate::render::{Renderer, bounds, image, measure};
use dispatch2::DispatchQueue;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSArray, NSNotification, NSPoint, NSString, NSTimer};
use qk_desktop::*;
use std::{
    cell::{Cell, OnceCell, RefCell},
    io,
    path::Path,
};

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}
fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}
thread_local! {static HOST:OnceCell<Host>=const{OnceCell::new()};}
fn with_host(f: impl FnOnce(&Host)) {
    HOST.with(|h| {
        if let Some(h) = h.get() {
            f(h)
        }
    })
}
fn notify() {
    DispatchQueue::main().exec_async(|| with_host(|h| h.poll(false)))
}

define_class!(
    // SAFETY: AppKit only invokes accessibility actions on this main-thread element.
    #[unsafe(super=NSAccessibilityElement)]
    #[thread_kind=MainThreadOnly]
    #[ivars=Action]
    struct AccessibleButton;
    impl AccessibleButton {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self)->bool{
            let action=self.ivars().clone();
            with_host(|h|h.apply(|a|{
                if a.frame.hits.iter().any(|hit|hit.action==action){a.act(action,h)}else{Outcome::Render}
            }));
            true
        }
    }
);

define_class!(
    // SAFETY: this panel and all its targets are confined to the AppKit thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[ivars=()]
    struct Panel;
    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self)->bool{true}
        #[unsafe(method(resignKeyWindow))]
        fn resign(&self){
            unsafe{let _:()=msg_send![super(self),resignKeyWindow];}
            with_host(|h|if let Ok(mut app)=h.app.try_borrow_mut()&&app.open&&!matches!(app.view.page,Page::Settings(_)){
                app.open=false;self.orderOut(None)
            });
        }
        #[unsafe(method(sendEvent:))]
        fn send(&self,event:&NSEvent){
            let mut handled=false;
            with_host(|h|{
                let p=event.locationInWindow();
                let (x,y)=(p.x,self.frame().size.height-p.y);
                match event.r#type(){
                    NSEventType::KeyDown=>{
                        let flags=event.modifierFlags();
                        let option=flags.contains(NSEventModifierFlags::Option);
                        let key=if flags.contains(NSEventModifierFlags::Command){
                            match event.keyCode(){12=>Some(Key::Quit),13=>Some(Key::Escape),43=>Some(Key::Settings),15=>Some(Key::Refresh),_=>None}
                        }else{
                            match event.keyCode(){
                                53=>Some(Key::Escape),36|49|76=>Some(Key::Enter),
                                48=>Some(if flags.contains(NSEventModifierFlags::Shift){Key::Previous}else{Key::Tab}),
                                123=>Some(Key::Left),124=>Some(Key::Right),
                                125=>Some(if option{Key::MoveDown}else{Key::Down}),126=>Some(if option{Key::MoveUp}else{Key::Up}),_=>None
                            }
                        };
                        if let Some(key)=key{handled=true;h.apply(|a|a.key(key,h));}
                    }
                    NSEventType::LeftMouseDown=>{
                        let action=h.app.try_borrow().ok().and_then(|a|a.frame.hit(x,y).map(|hit|hit.action.clone()));
                        if let Some(action)=action{
                            handled=true;
                            h.apply(|a|{a.view.focus=None;a.act(action,h)});
                        }
                    }
                    NSEventType::RightMouseDown=>{
                        handled=true;
                        h.apply(|a|{
                            let action=a.frame.hit(x,y).map(|h|h.action.clone()).unwrap_or(Action::Menu);
                            a.act(if matches!(action,Action::Account(_)){action}else{Action::Menu},h)
                        });
                    }
                    NSEventType::ScrollWheel=>{
                        handled=true;
                        let delta=-event.scrollingDeltaY()*if event.hasPreciseScrollingDeltas(){1.}else{16.};
                        if let Ok(mut a)=h.app.try_borrow_mut()&&a.scroll(delta){h.paint(&mut a)}
                    }
                    NSEventType::MouseMoved|NSEventType::MouseExited=>{
                        if let Ok(mut a)=h.app.try_borrow_mut()&&a.pointer(x,y){h.paint(&mut a)}
                    }
                    _=>{}
                }
            });
            if !handled{unsafe{let _:()=msg_send![super(self),sendEvent:event];}}
        }
        #[unsafe(method(toggle:))]
        fn toggle(&self,_:&NSButton){
            with_host(|h|{
                let menu=NSApplication::sharedApplication(self.mtm()).currentEvent().is_some_and(|e|e.r#type()==NSEventType::RightMouseUp||e.modifierFlags().contains(NSEventModifierFlags::Control));
                if menu{h.popup()}else{h.toggle(Page::Quotas)}
            })
        }
        #[unsafe(method(selectEntry:))]
        fn choose(&self,item:&NSMenuItem){with_host(|h|h.selected.set(Some(item.tag() as usize)))}
        #[unsafe(method(sessions:))]
        fn sessions(&self,_:&NSTimer){
            with_host(|h|if let Ok(mut a)=h.app.try_borrow_mut()&&a.session_tick(){h.paint(&mut a)});
        }
        #[unsafe(method(tick:))]
        fn tick(&self,_:&NSTimer){with_host(|h|h.poll(true))}
        #[unsafe(method(woke:))]
        fn woke(&self,_:&NSNotification){with_host(|h|{
            if let Ok(a)=h.app.try_borrow(){a.wake()}
            h.poll(true)
        })}
    }
);
struct Host {
    app: RefCell<App>,
    panel: Retained<Panel>,
    tray: Retained<NSStatusItem>,
    renderer: Renderer,
    selected: Cell<Option<usize>>,
    buttons: RefCell<Vec<Retained<AccessibleButton>>>,
    tips: RefCell<Vec<Retained<NSString>>>,
    settings: Cell<bool>,
    testing: bool,
}
impl Host {
    fn new(m: MainThreadMarker, app: App, testing: bool) -> Self {
        let obj = Panel::alloc(m).set_ivars(());
        // SAFETY: designated initializer. The host retains the reusable panel.
        let panel: Retained<Panel> = unsafe {
            msg_send![super(obj),initWithContentRect:bounds(rect(0.,0.,360.,300.)),styleMask:NSWindowStyleMask::Borderless|NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
        };
        unsafe { panel.setReleasedWhenClosed(false) }
        panel.setTitle(&ns("QuotaKite"));
        panel.setHasShadow(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setAcceptsMouseMovedEvents(true);
        let tray = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let button = tray.button(m).unwrap();
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        // SAFETY: target has a toggle: method and lives through the event loop.
        unsafe {
            button.setTarget(Some(&panel));
            button.setAction(Some(sel!(toggle:)));
        }
        Self {
            app: RefCell::new(app),
            panel,
            tray,
            renderer: Renderer::default(),
            selected: Cell::default(),
            buttons: RefCell::default(),
            tips: RefCell::default(),
            settings: Cell::default(),
            testing,
        }
    }
    fn dark(&self, view: &NSView) -> bool {
        unsafe {
            view.effectiveAppearance()
                .bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[
                    NSAppearanceNameDarkAqua,
                    NSAppearanceNameAqua,
                ]))
                .is_some_and(|a| &*a == NSAppearanceNameDarkAqua)
        }
    }
    fn status(&self, a: &App) {
        let Some(button) = self.tray.button(self.panel.mtm()) else {
            return;
        };
        let (f, tip) = a.desktop.status(
            now(),
            update::available(&a.desktop.settings).is_some(),
            &measure,
        );
        let icon = image(
            self.renderer
                .render(&f, self.dark(&button), 2., 0., (0., 0.)),
        );
        button.setImage(Some(&icon));
        button.setToolTip(Some(&ns(&tip)));
        unsafe {
            let _: () = msg_send![&*button,setAccessibilityLabel:&*ns(&format!("QuotaKite {tip}"))];
        }
    }
    fn paint(&self, a: &mut App) {
        if !a.open {
            return;
        }
        let m = self.panel.mtm();
        let settings = matches!(a.view.page, Page::Settings(_));
        let changed = self.settings.replace(settings) != settings;
        let anchor = self.tray.button(m).and_then(|b| b.window());
        let Some(screen) = anchor
            .as_ref()
            .and_then(|w| w.screen())
            .or_else(|| NSScreen::mainScreen(m))
        else {
            return;
        };
        let visible = screen.visibleFrame();
        let available = visible.size.height - 20.;
        a.draw(
            if settings {
                available.min(590.)
            } else {
                available
            },
            &measure,
        );
        let f = &a.frame;
        let (w, h) = (f.width, f.height);
        let frame = bounds(rect(0., 0., w, h));
        let root = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(m), frame);
        root.setMaterial(NSVisualEffectMaterial::Popover);
        root.setState(NSVisualEffectState::Active);
        root.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        root.setWantsLayer(true);
        if let Some(layer) = root.layer() {
            layer.setCornerRadius(14.);
            layer.setMasksToBounds(true);
        }
        let dark = self.panel.contentView().is_some_and(|v| self.dark(&v));
        let scale = screen.backingScaleFactor();
        let bitmap = self.renderer.render(f, dark, scale, 0., (0., 0.));
        let canvas = NSView::initWithFrame(NSView::alloc(m), frame);
        let layer = objc2_quartz_core::CALayer::layer();
        canvas.setLayer(Some(&layer));
        canvas.setWantsLayer(true);
        layer.setContentsScale(scale);
        // CALayer accepts a CGImage as contents and retains the backing pixels.
        if let Some(cg) = bitmap.CGImage() {
            unsafe {
                let _: () =
                    msg_send![&*layer,setContents:Retained::as_ptr(&cg).cast::<AnyObject>()];
            }
        }
        root.addSubview(&canvas);
        let area = |r: Rect| bounds(rect(r.x, h - r.y - r.h, r.w, r.h));
        let mut tips = vec![];
        let mut buttons = vec![];
        let mut children: Vec<Retained<NSAccessibilityElement>> = vec![];
        // SAFETY: strings and action targets are retained for the entire lifetime
        // of this view. AppKit accepts NSString as a static tooltip owner.
        unsafe {
            for (r, tip) in &f.tips {
                let text = ns(tip);
                canvas.addToolTipRect_owner_userData(area(*r), &text, std::ptr::null_mut());
                tips.push(text);
                if a.view.page == Page::Usage {
                    let e = NSAccessibilityElement::new();
                    let _: () = msg_send![&*e,setAccessibilityRole:NSAccessibilityStaticTextRole];
                    let _: () = msg_send![&*e,setAccessibilityLabel:&*ns(tip)];
                    let _: () = msg_send![&*e,setAccessibilityParent:&*canvas];
                    e.setAccessibilityFrameInParentSpace(area(*r));
                    children.push(e)
                }
            }
            for hit in &f.hits {
                let Some(r) = f.visible_area(hit) else {
                    continue;
                };
                let object = AccessibleButton::alloc(m).set_ivars(hit.action.clone());
                let e: Retained<AccessibleButton> = msg_send![super(object), init];
                let _: () = msg_send![&*e,setAccessibilityRole:NSAccessibilityButtonRole];
                let _: () = msg_send![&*e,setAccessibilityLabel:&*ns(&hit.label)];
                let _: () = msg_send![&*e,setAccessibilityParent:&*canvas];
                e.setAccessibilityFrameInParentSpace(area(r));
                buttons.push(e.clone());
                children.push(e.into_super());
            }
            let _: () = msg_send![&*canvas,setAccessibilityElement:false];
            let _: () = msg_send![&*canvas,setAccessibilityChildren:&*NSArray::from_retained_slice(&children)];
        }
        let was_visible = self.panel.isVisible();
        let mut origin = self.panel.frame().origin;
        if settings {
            if !was_visible || changed {
                origin = NSPoint::new(
                    visible.origin.x + (visible.size.width - w) / 2.,
                    visible.origin.y + (visible.size.height - h) / 2.,
                );
            } else {
                origin.y += self.panel.frame().size.height - h;
            }
        } else if let Some(anchor) = anchor {
            let bar = anchor.frame();
            origin = NSPoint::new(
                bar.origin.x + (bar.size.width - w) / 2.,
                bar.origin.y - h - 4.,
            );
        }
        origin.x = origin
            .x
            .min(visible.origin.x + visible.size.width - w - 6.)
            .max(visible.origin.x + 6.);
        origin.y = origin
            .y
            .min(visible.origin.y + visible.size.height - h)
            .max(visible.origin.y + 4.);
        self.panel.setMovableByWindowBackground(settings);
        if changed || !was_visible {
            self.panel.setLevel(if settings {
                NSNormalWindowLevel
            } else {
                NSPopUpMenuWindowLevel
            });
            self.panel.setCollectionBehavior(if settings {
                NSWindowCollectionBehavior::empty()
            } else {
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
            });
        }
        let target = bounds(rect(origin.x.round(), origin.y.round(), w, h));
        if self.panel.frame() != target {
            self.panel.setFrame_display(target, false);
        }
        if let Some(old) = self.panel.contentView() {
            for view in old.subviews().to_vec() {
                view.removeAllToolTips();
            }
        }
        self.panel.setContentView(Some(&root));
        self.tips.replace(tips);
        self.buttons.replace(buttons);
        if self.testing {
            self.panel.display()
        } else if !was_visible || changed {
            if settings {
                #[allow(deprecated)]
                NSApplication::sharedApplication(m).activateIgnoringOtherApps(true);
            }
            self.panel.makeKeyAndOrderFront(None)
        }
    }
    fn update(&self, a: &mut App, outcome: Outcome) {
        match outcome {
            Outcome::Close => {
                a.open = false;
                self.panel.orderOut(None)
            }
            Outcome::Quit => {
                let app = NSApplication::sharedApplication(self.panel.mtm());
                app.stop(None);
            }
            Outcome::Render => {
                self.status(a);
                self.paint(a)
            }
        }
    }
    fn poll(&self, tick: bool) {
        if let Ok(mut app) = self.app.try_borrow_mut() {
            if tick {
                app.tick()
            }
            let event = app.poll(self);
            if tick || event.is_some() {
                self.update(&mut app, event.unwrap_or(Outcome::Render))
            }
        }
    }
    fn apply(&self, f: impl FnOnce(&mut App) -> Outcome) {
        if let Ok(mut a) = self.app.try_borrow_mut() {
            let zh = a.desktop.zh();
            let outcome = f(&mut a);
            if zh != a.desktop.zh() {
                let m = self.panel.mtm();
                edit_menu(&NSApplication::sharedApplication(m), m, !zh)
            }
            self.update(&mut a, outcome)
        }
        self.poll(false);
    }
    fn toggle(&self, page: Page) {
        self.apply(|a| {
            if a.open && a.view.page == page {
                return Outcome::Close;
            }
            a.show(page);
            Outcome::Render
        })
    }
    fn popup(&self) {
        self.apply(|a| {
            if let Some(action) = self.menu(&a.desktop.menu()) {
                if matches!(action, Action::Usage | Action::Settings) {
                    a.open = true
                }
                return a.act(action, self);
            }
            Outcome::Render
        })
    }
}

impl Host {
    fn build_menu(&self, items: &[Item], actions: &mut Vec<Action>) -> Retained<NSMenu> {
        let m = self.panel.mtm();
        let menu = NSMenu::new(m);
        menu.setAutoenablesItems(false);
        for item in items {
            if item.title.is_empty() {
                menu.addItem(&NSMenuItem::separatorItem(m));
                continue;
            }
            // SAFETY: the target lives longer than this modal menu.
            let entry = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(m),
                    &ns(&item.title),
                    item.action.as_ref().map(|_| sel!(selectEntry:)),
                    &ns(""),
                )
            };
            if let Some(action) = &item.action {
                entry.setTag(actions.len() as isize);
                actions.push(action.clone());
                unsafe {
                    entry.setTarget(Some(&self.panel));
                }
                entry.setState(item.checked.into());
            } else if !item.children.is_empty() {
                entry.setSubmenu(Some(&self.build_menu(&item.children, actions)));
            } else {
                entry.setEnabled(false)
            }
            menu.addItem(&entry);
        }
        menu
    }
    fn smoke(&self) {
        self.toggle(Page::Quotas);
        {
            let state = self.app.borrow();
            for scale in [1., 2.] {
                let b = self
                    .renderer
                    .render(&state.frame, false, scale, 0., (0., 0.));
                assert_eq!(b.pixelsWide(), (scale * state.frame.width) as isize);
                assert_eq!(b.pixelsHigh(), (scale * state.frame.height) as isize);
            }
        }
        let hit = self
            .app
            .borrow()
            .frame
            .hits
            .iter()
            .position(|v| matches!(v.action, Action::Expand(_)));
        if let Some(i) = hit {
            let action = self.app.borrow().frame.hits[i].action.clone();
            let button = self
                .buttons
                .borrow()
                .iter()
                .find(|b| b.ivars() == &action)
                .unwrap()
                .clone();
            let ok: bool = unsafe { msg_send![&*button, accessibilityPerformPress] };
            assert!(ok);
            assert!(!self.app.borrow().view.expanded.is_empty());
        }
        self.apply(|a| a.act(Action::Usage, self));
        self.apply(|a| {
            a.pointer(220., 120.);
            Outcome::Render
        });
        self.apply(|a| a.key(Key::Settings, self));
        for _ in 0..4 {
            self.apply(|a| a.key(Key::Right, self));
            self.apply(|a| a.key(Key::Tab, self));
            assert!(self.app.borrow().view.focus.is_some());
            self.apply(|a| {
                a.scroll(100.);
                Outcome::Render
            });
        }
        self.apply(|a| a.key(Key::Escape, self));
        assert!(!self.app.borrow().open);
    }
}
impl Native for Host {
    fn menu(&self, items: &[Item]) -> Option<Action> {
        self.selected.set(None);
        let mut actions = vec![];
        let menu = self.build_menu(items, &mut actions);
        menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
        actions.get(self.selected.take()?).cloned()
    }
    fn alert(&self, title: &str, detail: &str) {
        let alert = NSAlert::new(self.panel.mtm());
        alert.setMessageText(&ns(title));
        alert.setInformativeText(&ns(detail));
        alert.runModal();
    }
    fn ask(&self, d: &Dialog) -> Option<String> {
        let m = self.panel.mtm();
        let alert = NSAlert::new(m);
        alert.setMessageText(&ns(&d.title));
        alert.setInformativeText(&ns(&d.detail));
        alert.addButtonWithTitle(&ns(&d.accept));
        alert.addButtonWithTitle(&ns(&d.cancel));
        let area = bounds(rect(0., 0., 300., 24.));
        let field = match &d.input {
            Input::Secret => Some(
                NSSecureTextField::initWithFrame(NSSecureTextField::alloc(m), area).into_super(),
            ),
            Input::Text(text) => {
                let field = NSTextField::initWithFrame(NSTextField::alloc(m), area);
                field.setStringValue(&ns(text));
                Some(field)
            }
            Input::Confirm => None,
        };
        if let Some(input) = &field {
            alert.setAccessoryView(Some(input));
            alert.window().setInitialFirstResponder(Some(input));
        }
        if alert.runModal() != 1000 {
            return None;
        }
        Some(field.map_or_else(String::new, |f| f.stringValue().to_string()))
    }
    fn login(&self, set: Option<bool>) -> Option<bool> {
        if !std::env::current_exe()
            .ok()?
            .ends_with("Contents/MacOS/QuotaKite")
        {
            return None;
        }
        // SAFETY: SMAppService is provided by ServiceManagement on macOS 13+.
        unsafe {
            let class = objc2::runtime::AnyClass::get(c"SMAppService")?;
            let service: Retained<AnyObject> = msg_send![class, mainAppService];
            if let Some(yes) = set {
                let error = std::ptr::null_mut::<*mut AnyObject>();
                let _: bool = if yes {
                    msg_send![&*service,registerAndReturnError:error]
                } else {
                    msg_send![&*service,unregisterAndReturnError:error]
                };
            }
            let status: isize = msg_send![&*service, status];
            Some(status == 1)
        }
    }
}
fn edit_menu(app: &NSApplication, m: MainThreadMarker, zh: bool) {
    let bar = NSMenu::new(m);
    let parent = NSMenuItem::new(m);
    let menu = NSMenu::new(m);
    // AppKit dispatches these standard editing selectors to the first responder.
    for (name, key, selector) in [
        (if zh { "剪切" } else { "Cut" }, "x", sel!(cut:)),
        (if zh { "复制" } else { "Copy" }, "c", sel!(copy:)),
        (if zh { "粘贴" } else { "Paste" }, "v", sel!(paste:)),
        (
            if zh { "全选" } else { "Select All" },
            "a",
            sel!(selectAll:),
        ),
    ] {
        unsafe {
            menu.addItemWithTitle_action_keyEquivalent(&ns(name), Some(selector), &ns(key));
        }
    }
    parent.setSubmenu(Some(&menu));
    bar.addItem(&parent);
    app.setMainMenu(Some(&bar));
}
pub fn run() -> io::Result<()> {
    if command()? {
        return Ok(());
    }
    let flag = |name: &str| std::env::args_os().any(|a| a == name);
    if flag("--probe") && flag("--controls") {
        return crate::probe::run();
    }
    let m = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(m);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    if let Some(folder) = std::env::args_os().skip_while(|a| a != "--png").nth(1) {
        let d = if flag("--demo") || flag("--empty") || flag("--data-root") {
            App::start(|| {})?.desktop
        } else {
            snapshot(true, true, flag("--zh"))?
        };
        return autoreleasepool(|_| Renderer::default().export(&d, Path::new(&folder)));
    }
    let test = flag("--ui-test") || flag("--probe");
    if !test && !flag("--demo") && !flag("--empty") && !flag("--data-root") {
        // The installed Swift app predates the Rust writer lock. Allow a
        // replacement launched during an update to wait for the old process.
        let current = NSRunningApplication::currentApplication();
        let other = || {
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&ns("local.quotakite"))
                .to_vec()
                .iter()
                .any(|app| app != &current && !app.isTerminated())
        };
        if flag("--after-update") {
            for _ in 0..300 {
                if !other() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        if other() {
            return Ok(());
        }
    }
    let mut state = App::start(notify)?;
    if flag("--probe") && !flag("--empty") {
        // Use the exact same three readings as the Swift panel harness.
        let d = &mut state.desktop;
        d.accounts.truncate(3);
        d.cache.clear();
        d.errors.clear();
        d.sessions.clear();
        d.usage = Default::default();
        for (a, value) in d.accounts.iter().zip([65., 33., 85.]) {
            let t = now();
            let resets = t + std::time::Duration::from_secs(90000);
            d.cache.insert(
                d.key(a),
                Reading::new(
                    vec![Window::new(Kind::Weekly, Some(value), Some(resets))],
                    t,
                ),
            );
        }
    }
    edit_menu(&app, m, state.desktop.zh());
    HOST.with(|cell| {
        let host = cell.get_or_init(|| Host::new(m, state, test));
        host.app.borrow_mut().initialize(host);
        host.status(&host.app.borrow());
        if test {
            app.finishLaunching();
            if flag("--probe") {
                host.benchmark()
            } else {
                host.smoke();
            }
            return;
        }
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: both observers live for the complete event loop.
        let timer = unsafe {
            center.addObserver_selector_name_object(
                &host.panel,
                sel!(woke:),
                Some(NSWorkspaceDidWakeNotification),
                None,
            );
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                30.,
                &host.panel,
                sel!(tick:),
                None,
                true,
            )
        };
        let sessions = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                1.,
                &host.panel,
                sel!(sessions:),
                None,
                true,
            )
        };
        if flag("--open-panel") || flag("--open-tokens") {
            DispatchQueue::main().exec_async(move || {
                with_host(|h| {
                    h.toggle(if flag("--open-tokens") {
                        Page::Usage
                    } else {
                        Page::Quotas
                    })
                })
            })
        }
        app.run();
        timer.invalidate();
        sessions.invalidate();
        host.app.borrow_mut().shutdown();
        unsafe { center.removeObserver(&host.panel) }
        NSStatusBar::systemStatusBar().removeStatusItem(&host.tray);
    });
    Ok(())
}

impl Host {
    fn benchmark(&self) {
        use std::{io::Write, time::Instant};
        println!("ready");
        io::stdout().flush().unwrap();
        for line in io::stdin().lines().map_while(Result::ok) {
            if line == "exit" {
                break;
            }
            if let Some(path) = line.strip_prefix("load ") {
                let root = std::path::PathBuf::from(path);
                std::thread::spawn(move || {
                    use qk_core::tokens::{Scanner, Stats};
                    let mut scanner = Scanner::new("2026-12-25".parse().unwrap());
                    loop {
                        scanner.scan(&root, &mut Stats::default()).unwrap();
                    }
                });
                println!("loading");
            } else {
                autoreleasepool(|_| {
                    let mut app = self.app.borrow_mut();
                    let t = Instant::now();
                    app.show(if line == "tokens" {
                        Page::Usage
                    } else {
                        Page::Quotas
                    });
                    self.paint(&mut app);
                    let elapsed = t.elapsed().as_nanos();
                    if line != "hold" {
                        app.open = false;
                        self.panel.setContentView(None);
                    }
                    println!("{elapsed}");
                })
            }
            io::stdout().flush().unwrap();
        }
    }
}
