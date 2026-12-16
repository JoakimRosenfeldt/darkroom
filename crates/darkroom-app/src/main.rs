mod state;
mod ui;
mod views;

use std::sync::Arc;

use darkroom_engine::{Backend, image_pipeline::ImagePipeline};
use gpui::{
    App, Bounds, Focusable, QuitMode, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions,
    prelude::*, px, size,
};

use crate::state::actions::{QuitApp, install_app_menus, register_keybindings};
use crate::state::app_state::DarkroomApp;

fn debug_startup() -> bool {
    std::env::var_os("DARKROOM_DEBUG_STARTUP").is_some()
}

fn open_main_window(
    backend: Arc<Backend>,
    pipeline: Arc<ImagePipeline>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<DarkroomApp>> {
    let display = cx.primary_display();
    let display_id = display.as_ref().map(|d| d.id());
    let bounds = Bounds::centered(display_id, size(px(1440.0), px(900.0)), cx);

    if debug_startup() {
        eprintln!(
            "[darkroom] opening window display={:?} bounds={:?}",
            display_id, bounds
        );
    }

    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            focus: true,
            show: true,
            window_min_size: Some(size(px(960.0), px(640.0))),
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
            window.activate();
            app
        },
    )?;

    // Activate AFTER the window exists so macOS brings the newly created window to front.
    cx.activate(true);

    let handle_for_activate = handle;
    cx.spawn(async move |cx| {
        let _ = cx.update(|cx| {
            cx.activate(true);
            let _ = handle_for_activate.update(cx, |_, window, _| {
                window.set_visible(true);
                window.activate();
            });
            if debug_startup() {
                eprintln!("[darkroom] post-launch window activation complete");
            }
        });
    })
    .detach();

    Ok(handle)
}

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
    let backend_for_reopen = backend.clone();
    let pipeline_for_reopen = pipeline.clone();
    let rt_for_reopen = tokio_rt.clone();

    let app = gpui_platform::application()
        .with_assets(crate::ui::icons::EmbeddedAssets)
        .with_quit_mode(QuitMode::LastWindowClosed);

    // Clicking the Dock icon on macOS activates the existing window or opens a new one.
    app.on_reopen(move |cx: &mut App| {
        if let Some(existing) = cx.windows().into_iter().next() {
            cx.activate(true);
            let _ = existing.update(cx, |_, window, _| {
                window.set_visible(true);
                window.activate();
            });
        } else {
            let _ = open_main_window(
                backend_for_reopen.clone(),
                pipeline_for_reopen.clone(),
                rt_for_reopen.clone(),
                cx,
            );
        }
    });

    app.run(move |cx: &mut App| {
        if debug_startup() {
            eprintln!("[darkroom] application did finish launching");
        }
        cx.on_action(|_: &QuitApp, cx| cx.quit());
        register_keybindings(cx);

        // Defer menu installation and window creation onto the foreground main-thread queue so
        // `gpui_ce_macos`'s `did_finish_launching` returns and releases its `MacPlatform` mutex
        // before `set_menus` / `open_window` acquire it (avoids an upstream `if let` lock
        // lifetime deadlock in `gpui_ce_macos 0.3.0` on macOS).
        let backend = backend.clone();
        let pipeline = pipeline.clone();
        let tokio_rt = tokio_rt.clone();
        cx.spawn(async move |cx| {
            let _ = cx.update(|cx| {
                install_app_menus(cx);
                open_main_window(backend, pipeline, tokio_rt, cx)
                    .expect("Failed to open Darkroom window");
            });
        })
        .detach();
    });

    backend_for_exit.shutdown();
}
