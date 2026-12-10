//! Interpolation follows Colorize::mix_oklab's first-color weight convention.
pub(super) fn color_phase<T: Copy>(normal: T, hover: T, press: T, phase: f32, mix: impl Fn(T, T, f32) -> T) -> T {
    let phase = phase.clamp(0., 2.);
    if phase <= 1. { mix(hover, normal, phase) } else { mix(press, hover, phase - 1.) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value(phase: f32) -> f32 { color_phase(0., 10., 20., phase, |first, second, weight| first * weight + second * (1. - weight)) }
    #[test]
    fn idle_hover_and_press_endpoints_are_not_reversed() {
        assert_eq!(value(0.), 0.);
        assert_eq!(value(1.), 10.);
        assert_eq!(value(2.), 20.);
    }
    #[test]
    fn both_directions_share_a_continuous_hover_anchor() {
        assert!((value(0.9999) - value(1.0001)).abs() < 0.003);
        assert_eq!(value(0.5), 5.);
        assert_eq!(value(1.5), 15.);
    }
    #[test]
    fn spring_overshoot_stays_in_the_palette() {
        assert_eq!(value(-1.), 0.);
        assert_eq!(value(3.), 20.);
    }
}
