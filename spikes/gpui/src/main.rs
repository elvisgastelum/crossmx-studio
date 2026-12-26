//! Runs the spike window. `--measure` runs a scripted measurement, prints
//! the results and quits; without it the window stays open for manual checks.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Entity, WindowBounds, WindowOptions,
    profiler::FrameDurationSnapshot,
};
use gpui_spike::{Spike, window_size};

/// Set when an idle or tokio check fails; `--measure` then exits with 1.
static FAILED: AtomicBool = AtomicBool::new(false);

fn main() {
    let measure = std::env::args().any(|arg| arg == "--measure");
    if measure {
        // A window that never opens or presents must not hang CI.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(120));
            eprintln!("measure: timed out after 120 s");
            std::process::exit(2);
        });
    }
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("tokio-worker")
        .enable_time()
        .build()
        .expect("tokio runtime");
    let handle = tokio.handle().clone();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    window_size(),
                    cx,
                ))),
                ..Default::default()
            };
            let opening = gpui_spike::open(Some(handle), options, cx);
            cx.spawn(async move |cx| {
                let (window, spike) = match opening.await {
                    Ok(opened) => opened,
                    Err(error) => {
                        eprintln!("window failed to open: {error:#}");
                        FAILED.store(true, Ordering::SeqCst);
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };
                let compositor = cx.update(|cx| cx.compositor_name());
                println!("opened: yes ({} {compositor})", std::env::consts::OS);
                if measure {
                    run_measurement(window, spike, cx).await;
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
    drop(tokio);
    if measure && FAILED.load(Ordering::SeqCst) {
        std::process::exit(1);
    }
}

async fn sleep(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn snapshot(window: AnyWindowHandle, cx: &mut AsyncApp) -> FrameDurationSnapshot {
    window
        .update(cx, |_, window, _| window.frame_duration_snapshot())
        .expect("window is open")
}

fn renders(spike: &Entity<Spike>, cx: &mut AsyncApp) -> u64 {
    cx.read_entity(spike, |spike, _| spike.renders.get())
}

/// Frames drawn and root renders over `ms` of doing nothing.
async fn idle(
    label: &str,
    window: AnyWindowHandle,
    spike: &Entity<Spike>,
    ms: u64,
    cx: &mut AsyncApp,
) {
    let draws = snapshot(window, cx).draw_duration_histogram.len();
    let before = renders(spike, cx);
    sleep(cx, ms).await;
    let draws = snapshot(window, cx).draw_duration_histogram.len() - draws;
    let rendered = renders(spike, cx) - before;
    let verdict = verdict(draws == 0 && rendered == 0);
    println!("idle {label}: {draws} frames drawn, {rendered} root renders in {ms} ms -> {verdict}");
}

fn verdict(pass: bool) -> &'static str {
    if pass {
        "PASS"
    } else {
        FAILED.store(true, Ordering::SeqCst);
        "FAIL"
    }
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.
}

async fn run_measurement(window: AnyWindowHandle, spike: Entity<Spike>, cx: &mut AsyncApp) {
    println!(
        "reduce motion read from the system: {}",
        cx.update(|cx| cx.reduce_motion())
    );
    // Let the first frames, fonts and the window animation settle.
    sleep(cx, 1500).await;
    idle("after open", window, &spike, 3000, cx).await;

    // Scripted scroll: 3,000 px/s is about 107 rows per second.
    let before = snapshot(window, cx);
    let started = std::time::Instant::now();
    spike.update(cx, |spike, cx| spike.start_auto_scroll(3000., cx));
    sleep(cx, 5000).await;
    spike.update(cx, |spike, cx| spike.stop_auto_scroll(cx));
    let elapsed = started.elapsed().as_secs_f64();
    let after = snapshot(window, cx);
    let mut draws = after.draw_duration_histogram.clone();
    draws.subtract(&before.draw_duration_histogram).ok();
    let mut presents = after.present_interval_histogram.clone();
    presents.subtract(&before.present_interval_histogram).ok();
    let frames = draws.len();
    let offset = cx.read_entity(&spike, |spike, _| f32::from(spike.scroll_offset()));
    println!(
        "scroll: {frames} frames in {elapsed:.2} s = {:.1} fps; draw p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; \
         present interval p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; final offset {offset:.0} px",
        frames as f64 / elapsed,
        ms(draws.value_at_quantile(0.5)),
        ms(draws.value_at_quantile(0.95)),
        ms(draws.max()),
        ms(presents.value_at_quantile(0.5)),
        ms(presents.value_at_quantile(0.95)),
        ms(presents.max()),
    );
    for interval in &after.by_refresh_interval {
        let earlier = before
            .by_refresh_interval
            .iter()
            .find(|e| e.refresh_interval == interval.refresh_interval);
        let delta = earlier.map_or_else(|| interval.clone(), |e| interval.since(e));
        println!(
            "scroll display {:?}: drawn {}, on time {}, late {}, missed refreshes {}",
            interval.refresh_interval,
            delta.frames_drawn,
            delta.frames_on_time,
            delta.frames_late,
            delta.missed_refreshes,
        );
    }
    sleep(cx, 500).await;
    idle("after scroll", window, &spike, 3000, cx).await;

    // One-shot animation: frames while it runs, then none.
    let before = snapshot(window, cx).draw_duration_histogram.len();
    spike.update(cx, |spike, cx| spike.play_animation(cx));
    sleep(cx, 1000).await;
    let frames = snapshot(window, cx).draw_duration_histogram.len() - before;
    println!("animation: {frames} frames drawn during its 800 ms run");
    idle("after animation", window, &spike, 2000, cx).await;

    // Tokio task -> futures channel -> cx.spawn -> entity update.
    spike.update(cx, |spike, cx| spike.start_worker(cx));
    sleep(cx, 1000).await;
    let messages = cx.read_entity(&spike, |spike, _| spike.worker_messages().to_vec());
    let verdict = verdict(messages.len() == 3);
    println!(
        "tokio channel: {} message(s) reached the window -> {verdict}",
        messages.len()
    );
    for message in messages {
        println!("  {message}");
    }
    idle("after tokio task", window, &spike, 2000, cx).await;
}
