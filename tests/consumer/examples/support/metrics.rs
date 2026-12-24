#[cfg(target_os = "macos")]
pub fn footprint() -> Option<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the flavor and full output buffer agree. Read only on success.
    unsafe {
        if libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            usage.as_mut_ptr().cast(),
        ) != 0
        {
            return None;
        }
        Some(usage.assume_init().ri_phys_footprint as f64 / 1e6)
    }
}
#[cfg(not(target_os = "macos"))]
pub fn footprint() -> Option<f64> {
    None
}

pub fn report(index: usize, w: &gpui::Window) -> bool {
    let frame = w.frame_duration_snapshot();
    let draw = frame.draw_duration_histogram;
    println!(
        "window={index} visible={} draws={} draw_p50_us={} draw_p95_us={} \
         dirty_to_present_p95_us={} inputs={}",
        w.is_visible(),
        draw.len(),
        draw.value_at_quantile(0.5) / 1000,
        draw.value_at_quantile(0.95) / 1000,
        frame.dirty_to_present_histogram.value_at_quantile(0.95) / 1000,
        w.input_latency_snapshot().latency_histogram.len()
    );
    w.is_visible()
}
