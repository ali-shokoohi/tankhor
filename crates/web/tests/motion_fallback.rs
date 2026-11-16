use web::shell::CONSOLE_STYLESHEET;

#[test]
fn nonessential_motion_has_reduced_and_pause_fallbacks() {
    let (ordinary, reduced) = CONSOLE_STYLESHEET
        .split_once("@media (prefers-reduced-motion: reduce)")
        .expect("reduced-motion fallback");

    assert!(!ordinary.contains("@keyframes"));
    assert!(!ordinary.contains("animation:"));
    assert!(!ordinary.contains("animation-name:"));
    assert!(!reduced.contains("opacity: 0"));
    assert!(reduced.contains("animation: none !important"));
    assert!(reduced.contains("transition: none !important"));
    assert!(reduced.contains("scroll-behavior: auto !important"));

    // The skip link remains available immediately; there is no automatic animation to pause.
    assert!(ordinary.contains(".tk-skip-link:focus"));
    assert!(ordinary.contains("transform: translateY(0)"));
}
