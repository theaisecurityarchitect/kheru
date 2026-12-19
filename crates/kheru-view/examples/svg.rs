//! Draws an SVG as a PNG: `svg <in.svg> <out.png> [longer side]`.

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        return Err("usage: svg <in.svg> <out.png> [longer side]".into());
    };
    let side = args.next().and_then(|s| s.parse().ok()).unwrap_or(1600);
    let data = std::fs::read(&from).map_err(|e| format!("{from}: {e}"))?;
    let limits = kheru_ooxml::Limits::default();
    let time = std::time::Duration::from_secs(30);
    let drawn = kheru_view::draw_svg(&data, side, 16_384, &limits, time)?;
    for note in &drawn.notes {
        eprintln!("not as it should be: {note}");
    }
    std::fs::write(&to, drawn.png).map_err(|e| format!("{to}: {e}"))
}
