//! The real editors, the way they run inside Platen's window: each opens a blank page, draws on it and saves it.
//! The window is clear and lets every click through, so nobody sees it. Before them comes one that falls over as it starts.
//!
//!     cargo run --example editors -- FOLDER        (they are fetched into FOLDER/tools)
//!     cargo run --example editors -- FOLDER may-fail   (one that cannot run on this computer has to say so)

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn main() {}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn main() {
    real::main();
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod real {
    use platen::craft::{self, BUILDS};
    use platen::desk::{Desk, Said};
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use winit::application::ApplicationHandler;
    use winit::dpi::{LogicalPosition, LogicalSize};
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::window::{Window, WindowId};

    /// What a person would do, once the page is open: a red box in VectorCraft, a brush stroke in PhotoCraft; then save.
    const DRAW: [&str; 2] = [
        "vectorcraft.execute('shape.rectangle', { x: 10, y: 10, width: 100, height: 50 })",
        r#"(async () => {
            const c = document.querySelector('canvas'), nap = ms => new Promise(r => setTimeout(r, ms));
            const p = (t, x, y, b) => c.dispatchEvent(new PointerEvent(t, { clientX: x, clientY: y, button: 0, buttons: b,
                pointerId: 1, pointerType: 'mouse', isPrimary: true, bubbles: true, cancelable: true }));
            const key = (k, o) => ['keydown', 'keyup'].forEach(t => (document.activeElement || c).dispatchEvent(
                new KeyboardEvent(t, { key: k, code: 'Key' + k.toUpperCase(), bubbles: true, cancelable: true, ...o })));
            p('pointermove', 450, 400, 0); await nap(200); c.focus(); key('b'); await nap(300);
            p('pointerdown', 450, 400, 1);
            for (let i = 0; i < 20; i++) { p('pointermove', 450 + i * 5, 400 + i * 3, 1); await nap(16); }
            p('pointerup', 545, 457, 0); await nap(800);
            key('s', navigator.platform.startsWith('Mac') ? { metaKey: true } : { ctrlKey: true });
        })()"#,
    ];

    /// The two ways an editor has of not starting: it falls over with its sign still up, or it writes on the sign.
    const BROKEN: [&str; 2] = [
        "<canvas></canvas><p id=a_loading>Loading…</p><script type=module>throw new Error('It failed to start')</script>",
        "<canvas></canvas><p id=a_loading>It failed to start: no graphics</p>",
    ];

    struct Try {
        dir: PathBuf,
        which: usize,
        /// How many of `BROKEN` are still to come.
        broken: usize,
        may_fail: bool,
        window: Option<Window>,
        desk: Option<Desk>,
        tell: mpsc::Sender<Said>,
        heard: mpsc::Receiver<Said>,
        since: Instant,
        drafts: usize,
        unsaved: bool,
    }

    impl ApplicationHandler for Try {
        fn resumed(&mut self, e: &ActiveEventLoop) {
            let about = Window::default_attributes()
                .with_inner_size(LogicalSize::new(1200.0, 800.0))
                .with_position(LogicalPosition::new(40.0, 60.0))
                .with_active(false)
                .with_visible(cfg!(windows));
            let w = e.create_window(about).unwrap();
            #[cfg(target_os = "macos")]
            unseen(&w);
            self.window = Some(w);
            self.start();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

        fn about_to_wait(&mut self, e: &ActiveEventLoop) {
            while let Ok(said) = self.heard.try_recv() {
                self.hear(said, e);
            }
            let name = BUILDS[self.which.min(1)].editor.name;
            assert!(self.since.elapsed() < Duration::from_secs(90), "{name} took too long");
            e.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(30)));
        }
    }

    impl Try {
        fn start(&mut self) {
            let build = &BUILDS[self.which];
            (self.desk, self.since, self.drafts, self.unsaved) = (None, Instant::now(), 0, false);
            let tell = self.tell.clone();
            let tell = move |s| _ = tell.send(s);
            let (window, at) = (self.window.as_ref().unwrap(), [0.0, 0.0, 1200.0, 800.0]);
            let tools = self.dir.join(if self.broken > 0 { format!("broken{}", self.broken) } else { "tools".into() });
            let desk = Desk::new(window, build, &tools, &self.dir.join("art"), at, tell);
            self.desk = Some(desk.unwrap());
        }

        fn next(&mut self, e: &ActiveEventLoop) {
            self.which += 1;
            if self.which == BUILDS.len() { e.exit() } else { self.start() }
        }

        fn hear(&mut self, said: Said, e: &ActiveEventLoop) {
            let build = &BUILDS[self.which];
            let (name, desk) = (build.editor.name, self.desk.as_ref().unwrap());
            let file = format!("blank.{}", craft::kind(build.editor));
            let ms = self.since.elapsed().as_millis();
            match said {
                Said::Failed(why) if self.broken > 0 => {
                    println!("one that cannot start: {why:?}, after {ms} ms");
                    assert!(why.contains("It failed to start"));
                    self.broken -= 1;
                    self.start();
                }
                _ if self.broken > 0 => panic!("it cannot start, and says {said:?}"),
                Said::Failed(why) if self.may_fail => {
                    println!("{name}: {why:?}, after {ms} ms");
                    self.next(e);
                }
                Said::Ready { live } => {
                    println!("{name}: ready after {ms} ms");
                    assert_eq!(live, self.which == 0);
                    desk.open(&file);
                    let draw = format!("setTimeout(() => {{ {} }}, 2500)", DRAW[self.which]);
                    desk.try_out(&draw);
                }
                Said::Unsaved(on) => self.unsaved |= on,
                Said::Draft { name: n, png } => {
                    let img = image::load_from_memory(&png).unwrap().into_rgba8();
                    let drawn = img.pixels().filter(|p| p.0[3] > 0).count();
                    println!("{name}: unsaved {n} is {:?}, {drawn} pixels drawn, after {ms} ms", img.dimensions());
                    assert!(n == file && drawn > 1000);
                    self.drafts += 1;
                    desk.try_out("vectorcraft.request('app.save', {})");
                }
                Said::Save { name: n, data } => {
                    println!("{name}: saved {n}, {} bytes, after {ms} ms", data.len());
                    assert_eq!(craft::name(&n).as_deref(), Some(file.as_str()), "it goes back where it came from");
                    let path = self.dir.join("out").join(&n);
                    std::fs::write(&path, data).unwrap();
                    let img = platen::link::read(&path, 800).unwrap();
                    let (clear, drawn) =
                        img.pixels().fold((0, 0), |n, p| if p.0[3] == 0 { (n.0 + 1, n.1) } else { (n.0, n.1 + 1) });
                    println!("{name}: Platen reads {:?}, {drawn} pixels drawn", img.dimensions());
                    assert!(drawn > 500 && clear > drawn, "what was drawn is there, on a clear page");
                    assert!(self.unsaved, "it said there was unsaved work");
                    assert!(self.drafts > 0 || self.which == 1);
                    self.next(e);
                }
                Said::Settled { .. } | Said::Key(_) | Said::Link(_) => {}
                Said::Failed(why) => panic!("{name}: {why}"),
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn unseen(w: &Window) {
        use objc2::{msg_send, runtime::AnyObject};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::AppKit(h) = w.window_handle().unwrap().as_raw() else { unreachable!() };
        // SAFETY: plain messages to the window just made, on its own thread.
        unsafe {
            let window: *mut AnyObject = msg_send![h.ns_view.as_ptr().cast::<AnyObject>(), window];
            let _: () = msg_send![window, setAlphaValue: 0.0f64];
            let _: () = msg_send![window, setIgnoresMouseEvents: true];
            // A covered page gets no frames, so stand above everything, on every space.
            let _: () = msg_send![window, setLevel: 101isize];
            let _: () = msg_send![window, setCollectionBehavior: 0x111usize];
            let _: () = msg_send![window, orderFrontRegardless];
        }
    }

    pub fn main() {
        let dir = PathBuf::from(std::env::args().nth(1).expect("a folder to work in"));
        for f in ["art", "out"] {
            std::fs::create_dir_all(dir.join(f)).unwrap();
        }
        for b in &BUILDS {
            if b.find(&dir.join("tools")).is_none() {
                b.get(&dir.join("tools")).unwrap();
            }
            for (n, page) in BROKEN.iter().enumerate() {
                let name = b.find(&dir.join("tools")).unwrap();
                let home = dir.join(format!("broken{}", n + 1)).join(name.file_name().unwrap());
                std::fs::create_dir_all(&home).unwrap();
                std::fs::write(home.join("index.html"), page).unwrap();
            }
            let page = craft::blank(b.editor, glam::vec2(20.0, 12.0));
            std::fs::write(dir.join("art").join(format!("blank.{}", craft::kind(b.editor))), page).unwrap();
        }
        let mut events = EventLoop::builder();
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            events.with_activation_policy(ActivationPolicy::Prohibited).with_activate_ignoring_other_apps(false);
        }
        let (tell, heard) = mpsc::channel();
        let mut t = Try {
            dir,
            which: 0,
            broken: BROKEN.len(),
            may_fail: std::env::args().nth(2).is_some_and(|a| a == "may-fail"),
            window: None,
            desk: None,
            tell,
            heard,
            since: Instant::now(),
            drafts: 0,
            unsaved: false,
        };
        events.build().unwrap().run_app(&mut t).unwrap();
        println!("Both work{}.", if t.may_fail { ", or say that they cannot" } else { "" });
    }
}
