use tauri::{LogicalSize, PhysicalPosition, Runtime, WebviewWindow};

#[derive(Clone, Copy)]
pub(crate) enum MainWindowMode {
    QuickCapture,
    FullLog,
}

impl MainWindowMode {
    fn desired_size(self) -> LogicalSize<f64> {
        match self {
            Self::QuickCapture => LogicalSize::new(500.0, 340.0),
            Self::FullLog => LogicalSize::new(1180.0, 780.0),
        }
    }

    fn minimum_size(self) -> LogicalSize<f64> {
        match self {
            Self::QuickCapture => LogicalSize::new(360.0, 300.0),
            Self::FullLog => LogicalSize::new(360.0, 360.0),
        }
    }
}

/// Fits the requested content size inside the current monitor's work area.
///
/// Tauri sizes the webview's client area in logical pixels. The monitor work
/// area and native window frame measurements are physical pixels, so this
/// converts after reserving the measured title bar and border space.
pub(crate) fn size_main_window<R: Runtime>(
    window: &WebviewWindow<R>,
    mode: MainWindowMode,
) -> tauri::Result<()> {
    let desired = mode.desired_size();
    let minimum = mode.minimum_size();
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        window.set_min_size(Some(minimum))?;
        window.set_size(desired)?;
        return Ok(());
    };

    let (frame_width, frame_height) = match (window.inner_size(), window.outer_size()) {
        (Ok(inner_size), Ok(outer_size)) => (
            outer_size.width.saturating_sub(inner_size.width),
            outer_size.height.saturating_sub(inner_size.height),
        ),
        _ => (0, 0),
    };
    let work_area = monitor.work_area();
    let scale_factor = monitor.scale_factor();
    let max_width = max_inner_logical(work_area.size.width, frame_width, scale_factor);
    let max_height = max_inner_logical(work_area.size.height, frame_height, scale_factor);
    let target_width = fitted_dimension(desired.width, max_width);
    let target_height = fitted_dimension(desired.height, max_height);
    let min_width = fitted_minimum(minimum.width, target_width);
    let min_height = fitted_minimum(minimum.height, target_height);

    window.set_min_size(Some(LogicalSize::new(min_width, min_height)))?;
    window.set_size(LogicalSize::new(target_width, target_height))?;

    if let Ok(current_position) = window.outer_position() {
        let physical_inner =
            LogicalSize::new(target_width, target_height).to_physical::<u32>(scale_factor);
        let target_outer_width = physical_inner.width.saturating_add(frame_width);
        let target_outer_height = physical_inner.height.saturating_add(frame_height);
        let x = clamp_position(
            current_position.x,
            work_area.position.x,
            work_area.size.width,
            target_outer_width,
        );
        let y = clamp_position(
            current_position.y,
            work_area.position.y,
            work_area.size.height,
            target_outer_height,
        );
        // Wayland compositors can reject client-side positioning. Resizing is
        // still useful there, and the compositor chooses a visible placement.
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    Ok(())
}

fn max_inner_logical(work_area_physical: u32, frame_physical: u32, scale_factor: f64) -> f64 {
    let available_physical = work_area_physical
        .saturating_sub(frame_physical)
        .saturating_sub(1);
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (f64::from(available_physical) / scale_factor)
        .floor()
        .max(1.0)
}

fn fitted_dimension(desired: f64, maximum: f64) -> f64 {
    desired.min(maximum).max(1.0)
}

fn fitted_minimum(minimum: f64, target: f64) -> f64 {
    minimum.min(target).max(1.0)
}

fn clamp_position(current: i32, origin: i32, area_extent: u32, window_extent: u32) -> i32 {
    let minimum = i64::from(origin);
    let maximum = (minimum + i64::from(area_extent) - i64::from(window_extent)).max(minimum);
    let clamped = i64::from(current).clamp(minimum, maximum);
    clamped.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::{clamp_position, fitted_dimension, fitted_minimum, max_inner_logical};

    #[test]
    fn logical_size_reserves_frame_and_scales_down_for_dpi() {
        let max_width = max_inner_logical(1400, 20, 1.5);
        let max_height = max_inner_logical(768, 80, 1.5);

        assert_eq!(fitted_dimension(1180.0, max_width), 919.0);
        assert_eq!(fitted_dimension(780.0, max_height), 458.0);
    }

    #[test]
    fn full_log_respects_work_area_below_the_taskbar() {
        let max_width = max_inner_logical(1920, 16, 1.0);
        let max_height = max_inner_logical(728, 40, 1.0);

        assert_eq!(fitted_dimension(1180.0, max_width), 1180.0);
        let height = fitted_dimension(780.0, max_height);
        assert_eq!(height, 687.0);
        assert!(height + 40.0 <= 728.0);
    }

    #[test]
    fn minimum_size_shrinks_when_the_work_area_is_smaller() {
        let target = fitted_dimension(1180.0, 280.0);
        assert_eq!(target, 280.0);
        assert_eq!(fitted_minimum(360.0, target), 280.0);
    }

    #[test]
    fn window_position_is_clamped_inside_the_work_area() {
        assert_eq!(clamp_position(-40, 120, 800, 500), 120);
        assert_eq!(clamp_position(500, 120, 800, 500), 420);
    }
}
