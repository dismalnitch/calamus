//! How long an equation takes to set, cold and warm, as typing would set
//! it: each time with one more character.
use std::time::Instant;
fn main() {
    let eq = std::env::args().nth(1).unwrap_or("sigma_y = sigma_0 + k_y / sqrt(d), quad ce(\"Fe2O3 + 3CO -> 2Fe + 3CO2\"), quad qty(\"250\", \"MPa\")".into());
    let o = calamus_math::Options::default();
    let t = Instant::now();
    calamus_math::set(&eq, o).unwrap();
    println!("cold: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut times = Vec::new();
    for n in 1..=eq.len() {
        if !eq.is_char_boundary(n) { continue }
        let t = Instant::now();
        let _ = calamus_math::set(&eq[..n], o);
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("typing ({} prefixes): median {:.2} ms, p90 {:.2} ms, max {:.2} ms", times.len(), times[times.len() / 2], times[times.len() * 9 / 10], times[times.len() - 1]);
}
