mod state;
mod ui;
mod views;

use std::sync::Arc;

use darkroom_engine::{Backend, image_pipeline::ImagePipeline};
use gpui::{
    App, Bounds, Focusable, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px,
    size,
};

use crate::state::actions::{install_app_menus, register_keybindings};
use crate::state::app_state::DarkroomApp;

fn main() {
    let tokio_rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("darkroom-io")
            .build()
            .expect("Failed to initialize Darkroom async runtime"),
    );

    let backend = Backend::new().expect("Failed to initialize Darkroom backend");
    let pipeline = Arc::new(ImagePipeline::new());

    let backend_for_exit = backend.clone();

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            register_keybindings(cx);
            install_app_menus(cx);
            cx.activate(true);

            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            let backend = backend.clone();
            let pipeline = pipeline.clone();
            let tokio_rt = tokio_rt.clone();

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Darkroom".into()),
                        appears_transparent: false,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let app = cx.new(|cx| DarkroomApp::new(backend, pipeline, tokio_rt, cx));
                    let focus_handle = app.read(cx).focus_handle(cx);
                    focus_handle.focus(window, cx);
                    app
                },
            )
            .expect("Failed to open Darkroom window");
        });

    backend_for_exit.shutdown();
}
