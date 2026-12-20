//! Prints the corners of preset shapes, for `tools/connection-points.sh`.
//! Each line of the input: the preset, the width, the height, and its
//! handles as `name=value`.

use std::io::BufRead;

fn main() {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap_or_default();
        let mut number = || words.next().and_then(|w| w.parse().ok()).unwrap_or(1.0);
        let (w, h) = (number(), number());
        let adjust: Vec<(String, f64)> = words
            .filter_map(|a| a.split_once('='))
            .filter_map(|(n, v)| Some((n.to_owned(), v.parse().ok()?)))
            .collect();
        println!("{:?}", kheru_view::corners(name, &adjust, w, h));
    }
}
