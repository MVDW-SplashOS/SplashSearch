//! Words that were not typed quite right.

/// How many letters may be wrong in a word this long.
fn may(long: usize) -> usize {
    match long {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// How many letters are wrong, missing, too many or the wrong way round in
/// `typed`, compared with `word`, or with its beginning (`begun`: somebody is
/// still typing). None: too many, it is another word.
///
/// In a short word a wrong letter makes another word (dogs, docs): there only
/// a forgotten, doubled or swapped one counts.
pub fn wrong(typed: &str, word: &str, begun: bool) -> Option<usize> {
    if typed == word {
        return Some(0);
    }
    // (elefant, foto)
    let sound = |w: &str| w.replace("ph", "f").chars().collect::<Vec<char>>();
    let (a, b) = (sound(typed), sound(word));
    if a == b {
        return Some(1);
    }
    // (many words begin a little like it)
    let most = if begun { usize::from(a.len() > 4) } else { may(a.len()) };
    // (numbers are not mistyped words: 2025 is not 2026)
    if most == 0 || a.len() > b.len() + most || (!begun && b.len() > a.len() + most) || a.iter().any(|c| !c.is_alphabetic()) {
        return None;
    }
    let b = &b[..b.len().min(a.len() + most)];
    let other = if a.len() <= 5 { most + 1 } else { 1 };
    // rows of the table for the letters before, one and two back
    let mut two: Vec<usize> = vec![];
    let mut one: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut now = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let mut n = (one[j] + 1).min(now[j - 1] + 1).min(one[j - 1] + if a[i - 1] == b[j - 1] { 0 } else { other });
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                n = n.min(two[j - 2] + 1);
            }
            now[j] = n;
        }
        if now.iter().all(|n| *n > most) {
            return None;
        }
        two = std::mem::replace(&mut one, now);
    }
    let last = a.len() - 1;
    // (what was typed last has to be there: else every word that begins with
    // all but the last letter would do)
    let ends = |j: usize| j > 0 && (b[j - 1] == a[last] || j > 1 && last > 0 && b[j - 1] == a[last - 1] && b[j - 2] == a[last]);
    let n = if begun { (0..one.len()).filter(|j| ends(*j)).map(|j| one[j]).min() } else { one.last().copied() }?;
    // (the first letter is seldom wrong, and never together with another)
    let n = if a.first() == b.first() || a.len() > 1 && b.len() > 1 && a[0] == b[1] && a[1] == b[0] { n } else { n + most.max(2) - 1 };
    (n <= most).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes() {
        let is = |a, b| wrong(a, b, false);
        assert_eq!((is("bicycle", "bicycle"), is("bicylce", "bicycle"), is("bycicle", "bicycle")), (Some(0), Some(1), Some(2)));
        assert_eq!((is("sunglases", "sunglasses"), is("umbrela", "umbrella"), is("umberlla", "umbrella")), (Some(1), Some(1), Some(1)));
        assert_eq!((is("tabel", "table"), is("clok", "clock"), is("treee", "tree")), (Some(1), Some(1), Some(1)));
        assert_eq!((is("elefant", "elephant"), is("fotograph", "photograph"), is("setings", "sewing")), (Some(1), Some(1), Some(2)));
        assert_eq!((is("", ""), wrong("huis", "historian", true), wrong("paraplu", "parachute", true)), (Some(0), None, None));
        // other words
        for (a, b) in [("dogs", "docs"), ("cat", "car"), ("boat", "boot"), ("hond", "bond"), ("2025", "2026"), ("img1234", "img1235"), ("bicycle", "bicycles and more")] {
            assert_eq!(is(a, b), None, "{a} {b}");
        }
        // while it is typed
        assert_eq!((wrong("fierf", "firefox", true), wrong("setings", "settings", true), wrong("calcl", "calculator", true)), (Some(1), Some(1), Some(1)));
        assert_eq!((wrong("fierf", "firefox", false), wrong("", "a", true), wrong("", "", true)), (None, None, Some(0)));
        assert_eq!((wrong("fiets", "files", true), wrong("hond", "honey", true)), (None, None));
    }
}
