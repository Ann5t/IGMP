//! One Slint window on the ArkUI thread. No idle render loop.
use slint::{
    ComponentHandle, LogicalPosition, PhysicalSize,
    platform::{
        self, EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};
use std::{
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
};

type Event = Box<dyn FnOnce() + Send>;

struct Dispatcher(Sender<Event>);
impl EventLoopProxy for Dispatcher {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Event) -> Result<(), slint::EventLoopError> {
        self.0
            .send(event)
            .map_err(|_| slint::EventLoopError::EventLoopTerminated)?;
        super::host::notify();
        Ok(())
    }
}
struct Driver(Rc<MinimalSoftwareWindow>, Sender<Event>);
impl Platform for Driver {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Dispatcher(self.1.clone())))
    }
}

pub struct Surface {
    pub window: Rc<MinimalSoftwareWindow>,
    events: Receiver<Event>,
    pub view: igmp_client::view::Player,
}

#[cfg(target_env = "ohos")]
fn system_font() -> Result<(&'static [u8], String), Box<dyn std::error::Error>> {
    // Provide the system family before constructing Slint's renderer. The
    // device font is used in place, never packaged or copied off the phone.
    let mut fonts = fontique::Collection::new(Default::default());
    let data = [
        "/system/fonts/HarmonyOS_Sans_SC.ttf",
        "/system/fonts/HarmonyOS_Sans.ttf",
        "/system/fonts/NotoSansCJK-Regular.ttc",
    ]
    .into_iter()
    .find_map(|p| std::fs::read(p).ok())
    .ok_or("system font")?;
    let bytes: &'static [u8] = Box::leak(data.into_boxed_slice());
    let faces = fonts.register_fonts(fontique::Blob::new(std::sync::Arc::new(bytes)), None);
    let family = faces
        .first()
        .and_then(|(id, _)| fonts.family_name(*id))
        .ok_or("font family")?
        .to_owned();
    use fontique::GenericFamily::{Monospace, SansSerif, Serif};
    for kind in [SansSerif, Serif, Monospace] {
        fonts.set_generic_families(kind, faces.iter().map(|f| f.0));
    }
    i_slint_core::font_collection::supply(fonts)?;
    Ok((bytes, family))
}

impl Surface {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(target_env = "ohos")]
        let (font, family) = system_font()?;
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        let (tx, events) = mpsc::channel();
        platform::set_platform(Box::new(Driver(window.clone(), tx)))?;
        let view = igmp_client::view::Player::new()?;
        view.set_mobile(true);
        #[cfg(target_env = "ohos")]
        {
            window.renderer().register_font_from_memory(font)?;
            view.set_system_family(family.into());
        }
        #[cfg(windows)]
        view.set_system_family("Microsoft YaHei UI".into());
        view.show()?;
        Ok(Self {
            window,
            events,
            view,
        })
    }
    pub fn drain(&self) {
        while let Ok(event) = self.events.try_recv() {
            event();
        }
        platform::update_timers_and_animations();
    }
    pub fn delay(&self) -> i32 {
        if self.window.has_active_animations() {
            return 16;
        }
        platform::duration_until_next_timer_update()
            .map_or(-1, |t| t.as_millis().clamp(1, i32::MAX as u128) as i32)
    }
    pub fn insets(&self, left: f32, top: f32, right: f32, bottom: f32) -> bool {
        if ![left, top, right, bottom]
            .iter()
            .all(|n| (0.0..=8192.0).contains(n))
        {
            return false;
        }
        self.view.set_left_safe(left);
        self.view.set_top_safe(top);
        self.view.set_right_safe(right);
        self.view.set_bottom_safe(bottom);
        true
    }
    pub fn touch(&self, kind: i32, x: f32, y: f32) -> bool {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.window.dispatch_event(match kind {
            0 => WindowEvent::PointerPressed { position, button },
            1 => WindowEvent::PointerMoved { position },
            2 | 3 => {
                self.window.dispatch_event(WindowEvent::PointerReleased {
                    position: if kind == 2 {
                        position
                    } else {
                        LogicalPosition::new(-100., -100.)
                    },
                    button,
                });
                // A lifted finger must not leave the last control hovered.
                WindowEvent::PointerExited
            }
            _ => return false,
        });
        true
    }
    pub fn render(&self, w: u32, h: u32, scale: f32, pixels: &mut [u8], reset: bool) -> i32 {
        if !(1..=8192).contains(&w)
            || !(1..=8192).contains(&h)
            || !(0.5..=10.).contains(&scale)
            || pixels.len() != w as usize * h as usize * 4
        {
            return -1;
        }
        let size = PhysicalSize::new(w, h);
        let scaled = self.window.scale_factor() != scale;
        let resized = self.window.size() != size;
        if scaled {
            self.window.dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        }
        if resized || scaled {
            self.window.set_size(size);
        }
        let full = reset || scaled || resized;
        if full {
            self.window.request_redraw();
        }
        self.drain();
        self.window.draw_if_needed(|renderer| {
            renderer.set_repaint_buffer_type(if full {
                RepaintBufferType::NewBuffer
            } else {
                RepaintBufferType::ReusedBuffer
            });
            renderer.render(
                bytemuck::cast_slice_mut::<_, PremultipliedRgbaColor>(pixels),
                w as usize,
            );
        }) as i32
    }
}
