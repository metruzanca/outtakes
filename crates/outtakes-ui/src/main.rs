#![allow(clippy::collapsible_if)]
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use fastframe_instance::{Claim, Slot};
use outtakes_core::APP_ID;

mod app;
mod icons;
mod timeline;
mod worker;

fn main() {
    let show_requested = Arc::new(AtomicBool::new(false));
    let ctx_slot: Arc<Mutex<Option<eframe::egui::Context>>> = Arc::new(Mutex::new(None));
    let slot = Slot::new(APP_ID);
    let show_flag = Arc::clone(&show_requested);
    let ctx_flag = Arc::clone(&ctx_slot);
    let _guard = match slot.claim("show", move |request| match request {
        "show" | "ping" => {
            show_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Ok(slot) = ctx_flag.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
            Some("ok".to_owned())
        }
        _ => None,
    }) {
        Claim::First(guard) => guard,
        Claim::Running(_) | Claim::Declined | Claim::Unanswered => return,
        _ => return,
    };

    eprintln!("outtakes: starting ui");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Outtakes")
            .with_inner_size([1180.0, 760.0])
            .with_app_id(APP_ID),
        ..Default::default()
    };
    let result = fastframe_graphics::Graphics::new("Outtakes").run_native(
        || options.clone(),
        || {
            Box::new(|cc| {
                let mut fonts = fastframe_fonts::FontSetup::default().definitions();
                let rendering = fastframe_text::detect();
                rendering.apply_to(&mut fonts);
                cc.egui_ctx.set_fonts(fonts);
                cc.egui_ctx
                    .all_styles_mut(|style| rendering.apply_to_visuals(&mut style.visuals));
                fastframe_ui::set_look(&cc.egui_ctx, fastframe_ui::Look::fastframe());
                egui_extras::install_image_loaders(&cc.egui_ctx);
                fastframe_icons::install::<icons::Icons>(&cc.egui_ctx);
                Ok(Box::new(app::OuttakesApp::new(
                    &cc.egui_ctx,
                    Arc::clone(&show_requested),
                    Arc::clone(&ctx_slot),
                )))
            })
        },
    );
    if let Err(err) = result {
        eprintln!("outtakes: {err}");
        std::process::exit(1);
    }
}
