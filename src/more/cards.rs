//! People and appointments, as phones and mail programs save them.

use super::*;
use crate::doc::markdown::unbase64;

/// One line: what it is, what it says about that, and the words.
struct Line {
    name: String,
    with: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn with(&self, name: &str) -> Option<&str> {
        self.with.iter().find(|w| w.0 == name).map(|w| w.1.as_str())
    }

    /// "\n" and "\," are how a line break and a comma are written.
    fn words(&self) -> String {
        plain(&self.value)
    }
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut all = s.chars();
    while let Some(c) = all.next() {
        match c {
            '\\' => match all.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

fn unquote(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'=').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    out
}

fn lines(d: Vec<u8>) -> Vec<Line> {
    let all = String::from_utf8_lossy(&crate::views::text::read_text(d).0).into_owned();
    let mut joined: Vec<String> = vec![];
    for l in all.split('\n').map(|l| l.trim_end_matches('\r')) {
        // A long line goes on in the next one, which begins with a space.
        if let Some(rest) = l.strip_prefix([' ', '\t'])
            && let Some(last) = joined.last_mut()
        {
            last.push_str(rest);
        } else if let Some(last) =
            joined.last_mut().filter(|l| l.ends_with('=') && l.to_uppercase().contains("QUOTED-PRINTABLE"))
        {
            last.pop();
            last.push_str(l);
        } else {
            joined.push(l.to_string());
        }
    }
    joined.iter().filter_map(|l| line(l)).collect()
}

fn line(l: &str) -> Option<Line> {
    let mut quoted = false;
    let end = l.char_indices().find(|(_, c)| {
        quoted ^= *c == '"';
        *c == ':' && !quoted
    })?;
    let mut parts = l[..end.0].split(';');
    // Some put a group before it: "item1.TEL".
    let name = parts.next()?.rsplit('.').next()?.trim().to_uppercase();
    let with: Vec<(String, String)> = parts
        .map(|p| {
            p.split_once('=')
                .map_or(("TYPE".into(), p.to_string()), |(a, b)| (a.to_uppercase(), b.trim_matches('"').to_string()))
        })
        .collect();
    let mut value = l[end.0 + 1..].to_string();
    if with.iter().any(|w| w.1.eq_ignore_ascii_case("quoted-printable")) {
        let set = with.iter().find(|w| w.0 == "CHARSET").and_then(|w| encoding_rs::Encoding::for_label(w.1.as_bytes()));
        value = set.unwrap_or(encoding_rs::UTF_8).decode(&unquote(&value)).0.into_owned();
    }
    Some(Line { name, with, value })
}

/// "home", "work", "mobile": what kind of number it is.
fn kind(l: &Line, what: &str) -> String {
    let types: Vec<String> =
        l.with.iter().filter(|w| w.0 == "TYPE").flat_map(|w| w.1.split(',')).map(|t| t.to_lowercase()).collect();
    let has = |t: &str| types.iter().any(|x| x == t);
    let place = if has("cell") {
        "mobile"
    } else if has("fax") {
        "fax"
    } else if has("work") {
        "work"
    } else if has("home") {
        "home"
    } else {
        ""
    };
    if place.is_empty() { what.to_string() } else { format!("{what} ({place})") }
}

pub fn contacts(d: Vec<u8>) -> Option<Vec<Block>> {
    let all = lines(d);
    let mut out = vec![];
    let mut rows: Vec<(String, String)> = vec![];
    let (mut name, mut picture) = (String::new(), None);
    for l in &all {
        let words = l.words();
        let list = || l.value.split(';').map(plain).filter(|p| !p.is_empty()).collect::<Vec<_>>();
        match l.name.as_str() {
            "BEGIN" => (rows, name, picture) = (vec![], String::new(), None),
            "FN" if !words.is_empty() => name = words,
            // Family, first, middle, before, after.
            "N" if name.is_empty() => {
                let p: Vec<String> = l.value.split(';').map(plain).collect();
                let order = [3, 1, 2, 0, 4].iter().filter_map(|i| p.get(*i)).filter(|p| !p.is_empty());
                name = order.cloned().collect::<Vec<_>>().join(" ");
            }
            "NICKNAME" => rows.push(("Nickname".into(), words)),
            "ORG" => rows.push(("Company".into(), list().join(", "))),
            "TITLE" | "ROLE" => rows.push(("Works as".into(), words)),
            "TEL" => rows.push((kind(l, "Phone"), words.trim_start_matches("tel:").to_string())),
            "EMAIL" => rows.push((kind(l, "Mail"), format!("mailto:{words}"))),
            "ADR" => rows.push((kind(l, "Address"), list().join("\n"))),
            "URL" => rows.push(("Website".into(), words)),
            "BDAY" => rows.push(("Birthday".into(), when(l))),
            "ANNIVERSARY" => rows.push(("Anniversary".into(), when(l))),
            "NOTE" => rows.push(("Note".into(), words)),
            "IMPP" | "X-SKYPE" | "X-JABBER" => rows.push(("Chat".into(), words)),
            "PHOTO" => picture = pages::written(&l.value).or_else(|| l.with("ENCODING").map(|_| unbase64(&l.value))),
            "END" if l.value.trim().eq_ignore_ascii_case("vcard") => {
                if !out.is_empty() {
                    out.push(Block::Line);
                }
                if name.is_empty() {
                    name = rows.first().map_or("No name".into(), |r| r.1.trim_start_matches("mailto:").to_string());
                }
                out.push(heading(2, &name));
                out.extend(picture.take().filter(|p| !p.is_empty()).map(Block::Picture));
                let has = rows.iter().map(|r| (r.0.as_str(), r.1.clone())).collect::<Vec<_>>();
                if has.iter().any(|r| !r.1.is_empty()) {
                    out.push(facts(has));
                }
            }
            _ => {}
        }
    }
    (!out.is_empty()).then_some(out)
}

/// 20240229T120000Z, 20240229, 2024-02-29: seconds, whether there is a time, and whether it is that of Greenwich.
fn time(s: &str) -> Option<(i64, bool, bool)> {
    let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
    let (day, clock) = s.trim().split_once(['T', ' ']).unwrap_or((s.trim(), ""));
    let (day, c) = (digits(day), digits(clock));
    if day.len() != 8 {
        return None;
    }
    let n = |s: &str, a: usize, b: usize| s.get(a..b).and_then(|v| v.parse::<i64>().ok());
    let (m, d) = (n(&day, 4, 6)?, n(&day, 6, 8)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let secs =
        seconds(n(&day, 0, 4)?, m, d, n(&c, 0, 2).unwrap_or(0), n(&c, 2, 4).unwrap_or(0), n(&c, 4, 6).unwrap_or(0));
    Some((secs, c.len() >= 4, clock.ends_with('Z')))
}

fn when(l: &Line) -> String {
    let Some((secs, clock, world)) = time(&l.value) else {
        // Without a year: --0229.
        return l.words();
    };
    let zone = l
        .with("TZID")
        .filter(|_| clock && !world)
        .map(|z| format!(" ({})", z.rsplit('/').next().unwrap_or(z).replace('_', " ")));
    format!("{}{}", moment(secs, clock, world), zone.unwrap_or_default())
}

/// "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=5" as a person says it.
fn repeats(s: &str) -> String {
    let get =
        |n: &str| s.split(';').find_map(|p| p.split_once('=').filter(|p| p.0.eq_ignore_ascii_case(n)).map(|p| p.1));
    let n: u32 = get("INTERVAL").and_then(|n| n.parse().ok()).unwrap_or(1);
    let unit = match get("FREQ").unwrap_or("").to_uppercase().as_str() {
        "DAILY" => "day",
        "WEEKLY" => "week",
        "MONTHLY" => "month",
        "YEARLY" => "year",
        "HOURLY" => "hour",
        _ => return s.to_string(),
    };
    let mut out = if n > 1 { format!("Every {n} {unit}s") } else { format!("Every {unit}") };
    if let Some(days) = get("BYDAY").filter(|_| unit == "week") {
        let names = [
            ("MO", "Monday"),
            ("TU", "Tuesday"),
            ("WE", "Wednesday"),
            ("TH", "Thursday"),
            ("FR", "Friday"),
            ("SA", "Saturday"),
            ("SU", "Sunday"),
        ];
        let days: Vec<&str> = days.split(',').filter_map(|d| names.iter().find(|n| n.0 == d).map(|n| n.1)).collect();
        if !days.is_empty() {
            out += &format!(" on {}", days.join(", "));
        }
    }
    if let Some(n) = get("COUNT") {
        out += &format!(", {n} times");
    }
    if let Some((secs, ..)) = get("UNTIL").and_then(time) {
        out += &format!(", until {}", moment(secs, false, false));
    }
    out
}

pub fn calendar(d: Vec<u8>) -> Option<Vec<Block>> {
    let all = lines(d);
    if !all.iter().any(|l| l.name == "BEGIN" && l.value.trim().eq_ignore_ascii_case("vcalendar")) {
        return None;
    }
    let mut out = vec![];
    let title = all.iter().find(|l| l.name == "X-WR-CALNAME").map(|l| l.words()).filter(|t| !t.is_empty());
    out.extend(title.map(|t| heading(1, &t)));
    let mut events: Vec<(i64, Vec<Block>)> = vec![];
    // Which parts we are in: an alarm inside an event has lines with the same names.
    let mut open: Vec<String> = vec![];
    let mut now: Vec<&Line> = vec![];
    for l in &all {
        let what = l.value.trim().to_uppercase();
        match l.name.as_str() {
            "BEGIN" => {
                open.push(what);
                if open.len() == 2 {
                    now.clear();
                }
            }
            "END" => {
                if open.len() == 2 && matches!(what.as_str(), "VEVENT" | "VTODO" | "VJOURNAL") {
                    events.push(event(&now, what == "VTODO"));
                }
                open.pop();
            }
            _ if open.len() == 2 => now.push(l),
            _ => {}
        }
    }
    events.sort_by_key(|e| e.0);
    for (i, (_, b)) in events.into_iter().enumerate() {
        if i > 0 {
            out.push(Block::Line);
        }
        out.extend(b);
    }
    Some(out)
}

fn event(all: &[&Line], task: bool) -> (i64, Vec<Block>) {
    let get = |n: &str| all.iter().find(|l| l.name == n).copied();
    let words = |n: &str| get(n).map(|l| l.words()).unwrap_or_default();
    let start = get("DTSTART").and_then(|l| time(&l.value));
    let end = get("DTEND").and_then(|l| time(&l.value));
    let from = get("DTSTART").map(when).unwrap_or_default();
    let to = match (start, end) {
        // A whole day ends where the next one begins.
        (Some((a, false, _)), Some((b, false, _))) => {
            if b - a > 86400 {
                moment(b - 86400, false, false)
            } else {
                String::new()
            }
        }
        _ => get("DTEND").map(when).unwrap_or_default(),
    };
    let person = |l: &Line| {
        let mail = l.value.trim();
        let mail = mail.get(7..).filter(|_| mail.to_lowercase().starts_with("mailto:")).unwrap_or(mail);
        l.with("CN").filter(|n| *n != mail).map_or(mail.to_string(), |n| format!("{n} ({mail})"))
    };
    let guests: Vec<String> = all.iter().filter(|l| l.name == "ATTENDEE").take(200).map(|l| person(l)).collect();
    let title =
        Some(words("SUMMARY")).filter(|t| !t.is_empty()).unwrap_or(if task { "Task" } else { "No title" }.into());
    let state = match words("STATUS").to_uppercase().as_str() {
        "CANCELLED" => "Canceled",
        "TENTATIVE" => "Not certain yet",
        "COMPLETED" => "Done",
        _ => "",
    };
    let mut out = vec![heading(2, &title)];
    out.push(facts(vec![
        (if to.is_empty() { "When" } else { "From" }, from),
        ("To", to),
        ("Due", get("DUE").map(when).unwrap_or_default()),
        ("Repeats", get("RRULE").map(|l| repeats(&l.value)).unwrap_or_default()),
        ("Where", words("LOCATION")),
        ("State", state.into()),
        ("Asked by", get("ORGANIZER").map(person).unwrap_or_default()),
        ("Guests", guests.join("\n")),
        ("Link", words("URL")),
    ]));
    let about = words("DESCRIPTION");
    if about.contains("</") || about.contains("<br") {
        out.extend(crate::doc::web::blocks(&about, &|_| None));
    } else {
        out.extend(parts(&about));
    }
    (start.map_or(i64::MAX, |s| s.0), out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{abuse, words};
    use super::*;

    #[test]
    fn people() {
        let d = b"BEGIN:VCARD\r\nVERSION:3.0\r\nN:Miller;Ann;;;\r\nFN:Ann\r\n  Miller\r\nitem1.TEL;TYPE=CELL,VOICE:+1 555\r\nEMAIL;TYPE=work:a@b.c\r\nADR;HOME:;;Main St 1;Town;;123;US\r\nNOTE;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:Gr=C3=BC=\r\n=C3=9Fe\r\nBDAY:1990-02-03\r\nPHOTO;ENCODING=b;TYPE=JPEG:aGk=\r\nEND:VCARD\r\nBEGIN:VCARD\r\nTEL:7\r\nEND:VCARD\r\n";
        let b = contacts(d.to_vec()).unwrap();
        let t = words(&b);
        for w in [
            "Ann Miller\n",
            "Phone (mobile)\t+1 555",
            "Mail (work)\ta@b.c",
            "Main St 1\nTown\n123\nUS",
            "Note\tGr\u{fc}\u{df}e",
            "1990",
        ] {
            assert!(t.contains(w), "{w}: {t}");
        }
        assert!(b.contains(&Block::Picture(b"hi".to_vec())) && b.contains(&heading(2, "7")));
        abuse(d, |b| drop(contacts(b)));
    }

    #[test]
    fn appointments() {
        let d = b"BEGIN:VCALENDAR\nX-WR-CALNAME:Mine\nBEGIN:VEVENT\nSUMMARY:Second\\, late\nDTSTART;TZID=Europe/Berlin:20240301T100000\nDTEND;TZID=Europe/Berlin:20240301T110000\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;COUNT=3\nBEGIN:VALARM\nDESCRIPTION:Alarm\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nSUMMARY:First\nDTSTART;VALUE=DATE:20240229\nDTEND;VALUE=DATE:20240301\nORGANIZER;CN=Ann:mailto:a@b.c\nDESCRIPTION:one\\n\\ntwo\nEND:VEVENT\nEND:VCALENDAR";
        let t = words(&calendar(d.to_vec()).unwrap());
        assert!(t.starts_with("Mine\n\nFirst\n\nWhen\t"), "{t}");
        for w in ["Ann (a@b.c)", "one\n\ntwo", "Second, late", "(Berlin)", "Every 2 weeks on Monday, Friday, 3 times"] {
            assert!(t.contains(w), "{w}: {t}");
        }
        assert!(!t.contains("Alarm"));
        abuse(d, |b| drop(calendar(b)));
    }
}
