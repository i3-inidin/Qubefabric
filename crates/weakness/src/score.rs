//! How severe a weakness is, as its public rating says.

/// Basic score of a CVSS 3 rating in tenths, from 0 to 100. Other ratings are not
/// understood.
pub(crate) fn score(rating: &str) -> Option<u8> {
    let parts = rating.strip_prefix("CVSS:3.")?;
    let value = |wanted: &str| {
        let pairs = parts.split('/').filter_map(|part| part.split_once(':'));
        let mut values = pairs.filter(|(name, _)| *name == wanted);
        values.next().map(|(_, value)| value)
    };
    let changed = value("S")? == "C";
    let way = match value("AV")? {
        "N" => 0.85,
        "A" => 0.62,
        "L" => 0.55,
        "P" => 0.2,
        _ => return None,
    };
    let effort = match value("AC")? {
        "L" => 0.77,
        "H" => 0.44,
        _ => return None,
    };
    let rights = match (value("PR")?, changed) {
        ("N", _) => 0.85,
        ("L", false) => 0.62,
        ("L", true) => 0.68,
        ("H", false) => 0.27,
        ("H", true) => 0.5,
        _ => return None,
    };
    let help = match value("UI")? {
        "N" => 0.85,
        "R" => 0.62,
        _ => return None,
    };
    let mut kept = 1.0;
    for name in ["C", "I", "A"] {
        kept *= match value(name)? {
            "H" => 1.0 - 0.56,
            "L" => 1.0 - 0.22,
            "N" => 1.0,
            _ => return None,
        };
    }
    let damage: f64 = 1.0 - kept;
    let damage = if changed {
        7.52 * (damage - 0.029) - 3.25 * (damage - 0.02).powi(15)
    } else {
        6.42 * damage
    };
    if damage <= 0.0 {
        return Some(0);
    }
    let sum = damage + 8.22 * way * effort * rights * help;
    let sum = if changed { 1.08 * sum } else { sum };
    // Rounded up to a tenth. The specification avoids errors of the computer so.
    let fine = (sum.min(10.0) * 100_000.0).round() as u32;
    u8::try_from(fine.div_ceil(10_000)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_ratings_have_their_score() {
        for (rating, expected) in [
            ("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H", 98),
            ("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:C/C:H/I:H/A:H", 100),
            ("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:H", 75),
            ("CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N", 61),
            ("CVSS:3.0/AV:L/AC:L/PR:L/UI:N/S:U/C:H/I:H/A:H", 78),
            ("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:N", 0),
        ] {
            assert_eq!(score(rating), Some(expected), "{rating}");
        }
    }

    #[test]
    fn anything_else_has_none() {
        assert_eq!(score("CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N"), None);
        assert_eq!(score("CVSS:3.1/AV:N"), None);
        assert_eq!(score("high"), None);
    }
}
