//! The words of a song with their times. They come from the song itself, from a file beside it, or from listening to it.

use crate::captions::Line;

#[derive(Default)]
pub struct Lyrics {
    /// In order. One without words is a part where nobody sings.
    pub lines: Vec<Line>,
    /// The words as somebody wrote them down, but without times.
    plain: Vec<String>,
    heard: Vec<Line>,
    /// Grows with every change, so that the view knows when to measure again.
    pub changes: usize,
    pub exact: bool,
    /// It was heard to its end.
    pub done: bool,
}

impl Lyrics {
    /// What the file itself says.
    pub fn new(words: &str) -> Lyrics {
        let mut l = Lyrics::default();
        let timed = crate::tags::timed(words);
        if timed.len() > 1 {
            let ends = timed.iter().skip(1).map(|t| t.0).chain([f64::MAX]);
            l.lines = timed.iter().zip(ends).map(|(t, to)| Line { from: t.0, to, text: t.1.clone() }).collect();
            l.lines = with_pauses(&l.lines);
            (l.exact, l.changes) = (true, 1);
        } else {
            l.plain = words.lines().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
        }
        l
    }

    /// Words that are only shown, because nobody knows yet when they are sung.
    pub fn plain(&self) -> &[String] {
        if self.lines.is_empty() || !self.plain.is_empty() && !self.done { &self.plain } else { &[] }
    }

    pub fn add(&mut self, l: Line) {
        let l = sung(l);
        let at = self.heard.partition_point(|h| h.from <= l.from);
        self.heard.insert(at, l);
        self.lines = with_pauses(&self.heard);
        self.changes += 1;
    }

    pub fn finish(&mut self, heard: Vec<Line>) {
        self.heard = heard.into_iter().map(sung).collect();
        let timed = if self.plain.is_empty() { None } else { align(&self.plain, &self.heard) };
        // Where the two have too little in common, the written words stay as they are.
        self.done = self.plain.is_empty() || timed.is_some();
        self.lines = with_pauses(timed.as_deref().unwrap_or(&self.heard));
        self.changes += 1;
    }

    /// The line that is sung now.
    pub fn now(&self, t: f64) -> Option<usize> {
        // A little early, so that the eye is there when the voice is.
        self.lines.partition_point(|l| l.from <= t + 0.15).checked_sub(1)
    }
}

/// Songs are written without a full stop at the end of a line.
fn sung(l: Line) -> Line {
    let text = l.text.trim_end_matches([',', ';', '。', '，']);
    let text = if text.ends_with("..") { text } else { text.trim_end_matches('.') };
    Line { text: text.to_string(), ..l }
}

/// Long parts without words become a line of their own.
fn with_pauses(lines: &[Line]) -> Vec<Line> {
    const LONG: f64 = 5.0;
    let mut all: Vec<Line> = vec![];
    let mut before = 0.0;
    for l in lines {
        if l.text.is_empty() {
            continue;
        }
        if l.from - before > LONG {
            all.push(Line { from: before, to: l.from, text: String::new() });
        }
        before = l.to.max(before);
        all.push(l.clone());
    }
    all
}

fn words(s: &str) -> Vec<String> {
    let clean = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    s.split_whitespace().map(clean).filter(|w| !w.is_empty()).collect()
}

/// Gives written lines the times at which the same words were heard. None when it seems to be another song.
fn align(plain: &[String], heard: &[Line]) -> Option<Vec<Line>> {
    let a: Vec<(usize, usize, String)> = plain
        .iter()
        .enumerate()
        .flat_map(|(i, l)| words(l).into_iter().enumerate().map(move |(k, w)| (i, k, w)))
        .collect();
    let b: Vec<(f64, String)> = heard
        .iter()
        .flat_map(|l| {
            let w = words(&l.text);
            let each = (l.to - l.from) / w.len().max(1) as f64;
            w.into_iter().enumerate().map(move |(k, w)| (l.from + each * k as f64, w))
        })
        .collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 || n * m > 30_000_000 {
        return None;
    }
    // The longest row of words that both have in the same order.
    let w = m + 1;
    let mut long = vec![0u16; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            long[i * w + j] = if a[i].2 == b[j].1 {
                long[(i + 1) * w + j + 1].saturating_add(1)
            } else {
                long[(i + 1) * w + j].max(long[i * w + j + 1])
            };
        }
    }
    if (long[0] as usize) * 4 < n {
        return None;
    }
    let mut times: Vec<Option<f64>> = vec![None; plain.len()];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i].2 == b[j].1 {
            // About as many words before it in its line as it takes to sing them.
            times[a[i].0].get_or_insert((b[j].0 - a[i].1 as f64 * 0.3).max(0.0));
            (i, j) = (i + 1, j + 1);
        } else if long[(i + 1) * w + j] >= long[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    // Lines that were not understood lie evenly between their neighbors.
    let end = b.last()?.0 + 3.0;
    let mut k = 0;
    while k < times.len() {
        if times[k].is_none() {
            let to = (k..times.len()).find(|x| times[*x].is_some());
            let gap = to.unwrap_or(times.len()) - k;
            let last = to.and_then(|t| times[t]).unwrap_or(end);
            let first = if k > 0 { times[k - 1].unwrap_or(0.0) } else { (last - 3.0 * gap as f64).max(0.0) };
            let steps = gap + (k > 0) as usize;
            for x in 0..gap {
                let part = (x + (k > 0) as usize) as f64 / steps as f64;
                times[k + x] = Some(first + (last - first).max(0.0) * part);
            }
            k += gap;
        } else {
            k += 1;
        }
    }
    let mut from: Vec<f64> = times.into_iter().map(|t| t.unwrap_or(0.0)).collect();
    for k in 1..from.len() {
        from[k] = from[k].max(from[k - 1] + 0.05);
    }
    let to = |k: usize| {
        let next = from.get(k + 1).copied().unwrap_or(from[k] + 6.0);
        next.min(from[k] + 1.5 + words(&plain[k]).len() as f64 * 0.7)
    };
    Some(plain.iter().enumerate().map(|(k, t)| Line { from: from[k], to: to(k), text: t.clone() }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(from: f64, to: f64, text: &str) -> Line {
        Line { from, to, text: text.into() }
    }

    #[test]
    fn written_words_get_the_times_of_the_heard_ones() {
        let plain = ["Hello, my old friend", "Nobody got this one", "Walk with me again"].map(String::from);
        let heard = [l(10.0, 14.0, "hello my cold friend"), l(30.0, 34.0, "walk with me a gain")];
        let a = align(&plain, &heard).unwrap();
        assert_eq!(a.iter().map(|l| l.from).collect::<Vec<_>>(), [10.0, 20.0, 30.0]);
        assert_eq!(a[0].text, plain[0]);
        assert!(align(&plain, &[l(0.0, 1.0, "something else is sung here")]).is_none());
    }

    #[test]
    fn a_long_pause_is_a_line() {
        let mut w = Lyrics::default();
        w.add(l(30.0, 32.0, "b"));
        w.add(l(10.0, 12.0, "a."));
        assert_eq!(w.lines.iter().map(|l| &l.text[..]).collect::<Vec<_>>(), ["", "a", "", "b"]);
        assert_eq!((w.now(1.0), w.now(9.9), w.now(11.0), w.now(99.0)), (Some(0), Some(1), Some(1), Some(3)));
        let w = Lyrics::new("[00:01.0]one\n[00:04.0]two");
        assert!(w.exact && w.now(0.0).is_none() && w.lines.len() == 2);
    }
}
