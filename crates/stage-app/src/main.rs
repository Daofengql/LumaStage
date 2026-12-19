#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod app_preset;
mod benchmark;
mod body_input;
mod glasses;
mod ipc_handler;
mod library;
#[cfg(test)]
mod projection_tests;
mod scene;
mod settings_window;
mod tracking_io;
mod tray;
mod verify_suite;
mod video;
mod window_win32;
use stage_render::BgMode;
use std::path::PathBuf;
use winit::event_loop::EventLoop;

fn main() -> anyhow::Result<()> {
    std::panic::set_hook(Box::new(|msg| settings_window::log_line(&msg.to_string())));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let has = |key: &str| args.iter().any(|v| v == key);
    let value = |key: &str| {
        args.iter()
            .position(|a| a == key)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
    };
    if has("--validate") {
        let path =
            value("--validate").ok_or_else(|| anyhow::anyhow!("--validate 需要模型包路径"))?;
        let result = stage_core::AvatarPackage::load(&path).and_then(|package| package.inspect());
        let report = match &result {
            Ok(info) => serde_json::json!({"valid":true,"package":info}),
            Err(err) => serde_json::json!({"valid":false,"error":format!("{err:#}")}),
        };
        let json = serde_json::to_string_pretty(&report)?;
        if let Some(out) = value("--report") {
            anyhow::ensure!(
                out.extension().is_some_and(|v| v == "json"),
                "报告需要 .json 扩展名"
            );
            std::fs::write(out, &json)?;
        }
        println!("{json}");
        result?;
        return Ok(());
    }
    let file = value("--model").or_else(|| {
        args.first().map(PathBuf::from).filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("avatar"))
        })
    });
    if let Some(out) = value("--benchmark") {
        anyhow::ensure!(
            out.extension().is_some_and(|v| v == "json"),
            "需要 .json 报告路径"
        );
        let path = file.ok_or_else(|| anyhow::anyhow!("需要 --model 指定角色文件"))?;
        return benchmark::run(&path, &out)
            .inspect_err(|e| settings_window::log_line(&format!("{e:#}")));
    }
    if let Some(out) = value("--verify-dir") {
        let path = file
            .or_else(|| library::scan().first().map(|e| e.path.clone()))
            .ok_or_else(|| anyhow::anyhow!("缺少模型包"))?;
        return verify_suite::run_verify_suite(&out, &path)
            .inspect_err(|e| settings_window::log_line(&format!("{e:#}")));
    }
    let bg = ["green", "blue", "studio", "transparent"]
        .into_iter()
        .find(|s| has(&format!("--{s}")))
        .map(BgMode::parse);
    let event_loop = EventLoop::<tray::UserEvent>::with_user_event().build()?;
    let mut app = app::Launcher::new(
        event_loop.create_proxy(),
        file,
        bg,
        has("--quiet") && !has("--settings"),
    );
    event_loop.run_app(&mut app)?;
    Ok(())
}
