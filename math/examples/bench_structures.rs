//! How long a skeletal structure takes to set: the first (CeTZ loads), then
//! edits to a whole structure, as typing chemfig would make them.
use std::time::Instant;
fn main() {
    let o = calamus_math::Options::default();
    let base = r"\chemfig{*6(-=-=(-COOH)-=)}";
    let t = Instant::now();
    calamus_math::set_tex(base, o).unwrap();
    println!("first structure: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut times = Vec::new();
    for atom in ["C", "CO", "COO", "COOH", "CH_3", "OH", "NH_2", "Cl", "Br", "CN"] {
        for ring in ["*6(-=-=(-X)-=)", "*6(-=-(-X)=-=)", "**6(---(-X)---)", "*5(-=-(-X)=-)"] {
            let tex = format!(r"\chemfig{{{}}}", ring.replace('X', atom));
            let t = Instant::now();
            calamus_math::set_tex(&tex, o).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("edits ({}): median {:.1} ms, p90 {:.1} ms, max {:.1} ms", times.len(), times[times.len() / 2], times[times.len() * 9 / 10], times[times.len() - 1]);
}
