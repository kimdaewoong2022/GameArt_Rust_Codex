//! Opt-in Windows integration test against the real Tauri IPC and built React assets.
//! A separate data directory prevents this test from opening existing user projects.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::sync::mpsc;
use tauri::WebviewWindowBuilder;

#[test]
#[ignore = "requires Windows WebView2 and a built frontend"]
fn standalone_webview() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().to_owned();
    let mut context = tauri::generate_context!();
    let mut window = context.config_mut().app.windows.pop().unwrap();
    context.config_mut().identifier = "studio.gameart.klein.tests".into();
    let (send, receive) = mpsc::channel();
    let gpu = std::env::var("GAMEART_GPU_SMOKE").is_ok_and(|v| v == "1");
    let ideas = !gpu && std::env::var("GAMEART_IDEAS_SMOKE").is_ok_and(|v| v == "1");
    // Probe logical client sizes without changing the machine's display settings.
    if let Ok(viewport) = std::env::var("GAMEART_TEST_VIEWPORT") {
        assert!(!gpu && !ideas, "layout checks require offline mode");
        let (w, h) = viewport.split_once('x').expect("use widthxheight");
        window.width = w.parse::<u16>().expect("logical width").into();
        window.height = h.parse::<u16>().expect("logical height").into();
        assert!(window.width >= window.min_width.unwrap_or(1.0));
        assert!(window.height >= window.min_height.unwrap_or(1.0));
    }
    let reference = if gpu {
        std::env::var_os("GAMEART_AUTO_PNG").map(|path| {
            let path = std::path::PathBuf::from(path);
            assert!(path.metadata().unwrap().len() <= 16 * 1024 * 1024);
            let bytes = std::fs::read(path).unwrap();
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            STANDARD.encode(bytes)
        })
    } else {
        None
    };
    let timeout = if reference.is_some() || ideas {
        420
    } else {
        120
    };
    if !gpu {
        // Keep both services offline unless the local planner test is explicitly enabled.
        let comfy = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let planner = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        // An explicit path keeps the diagnostic inside the fixture.
        let models = root.join("models");
        std::fs::write(
            root.join("settings.json"),
            format!(
                r#"{{"modelDir":"{}","comfyPort":{},"lmPort":{}}}"#,
                models.to_str().unwrap().replace('\\', "\\\\"),
                comfy.local_addr().unwrap().port(),
                if ideas {
                    1234
                } else {
                    planner.local_addr().unwrap().port()
                }
            ),
        )
        .unwrap();
    }
    let app = desktop()
        .any_thread()
        .setup(move |app| {
            start_engine(app, &root)?;
            let script = include_str!("native_test.js")
                .replace("/*REFERENCE*/", reference.as_deref().unwrap_or_default())
                .replace("/*IDEAS*/false", if ideas { "true" } else { "false" })
                .replace("/*GPU*/false", if gpu { "true" } else { "false" });
            WebviewWindowBuilder::from_config(app, &window)?
                .visible(false)
                .data_directory(root.join("webview"))
                .initialization_script(&script)
                .on_document_title_changed(move |window, title| {
                    if title.starts_with("QA:") {
                        let _ = send.send(title);
                        window.app_handle().exit(0);
                    }
                })
                .build()?;
            let handle = app.handle().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(timeout));
                handle.exit(1);
            });
            Ok(())
        })
        .build(context)
        .expect("build test WebView");
    let status = app.run_return(|_, _| {});
    let report = receive
        .try_recv()
        .expect("WebView did not report a result before timeout");
    println!("{report}");
    assert_eq!(status, 0);
    assert!(report.starts_with("QA:PASS"), "{report}");
}
