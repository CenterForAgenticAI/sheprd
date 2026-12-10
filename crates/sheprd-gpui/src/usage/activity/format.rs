//! How the Usage section writes token counts, costs, and agents.

use crate::config::Theme;

/// `364B`, `4.05B`, `118M`, `12K`: three significant figures at most.
pub(crate) fn tokens(count: i64) -> String {
    let value = count.max(0) as f64;
    let (scaled, unit) = match value {
        v if v >= 1e9 => (v / 1e9, "B"),
        v if v >= 1e6 => (v / 1e6, "M"),
        v if v >= 1e3 => (v / 1e3, "K"),
        v => return format!("{v:.0}"),
    };
    let digits = if scaled >= 100. {
        0
    } else if scaled >= 10. {
        1
    } else {
        2
    };
    format!("{scaled:.digits$}{unit}")
}

/// `$114,841.73`.
pub(crate) fn cost(dollars: f64) -> String {
    let cents = (dollars.max(0.) * 100.).round() as u64;
    let (whole, cents) = (cents / 100, cents % 100);
    let digits = whole.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("${grouped}.{cents:02}")
}

/// `12.3%` of `whole`, or `0%` of nothing.
pub(crate) fn percent(part: f64, whole: f64) -> String {
    if whole <= 0. {
        return "0%".into();
    }
    let share = part / whole * 100.;
    if share > 0. && share < 0.1 {
        "<0.1%".into()
    } else {
        format!("{share:.1}%")
    }
}

/// The name an agent's traces id reads as; product names are not translated.
pub(crate) fn agent(id: &str) -> String {
    match id {
        "claude" => "Claude Code".into(), // i18n: data
        "codex" => "Codex".into(),        // i18n: data
        "pi" => "Pi".into(),              // i18n: data
        "omp" => "omp".into(),
        "opencode" => "OpenCode".into(), // i18n: data
        "agy" => "Antigravity".into(),   // i18n: data
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

/// The color an agent is drawn in, the same in the chart and the lists.
pub(crate) fn agent_color(theme: &Theme, id: &str) -> u32 {
    match id {
        "claude" => theme.ink(0xd9_82_5b),
        "codex" => theme.subtext(),
        "pi" => theme.ink(0x5b_8d_ef),
        "agy" => theme.ink(0x9a_8e_e0),
        "opencode" => theme.ink(0xc9_a2_27),
        "omp" => theme.ink(0x4f_a8_8a),
        _ => theme.muted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_costs_read_short() {
        assert_eq!(tokens(364_000_000_000), "364B");
        assert_eq!(tokens(4_050_000_000), "4.05B");
        assert_eq!(tokens(118_400_000), "118M");
        assert_eq!(tokens(12_345), "12.3K");
        assert_eq!(tokens(999), "999");
        assert_eq!(cost(114_841.734), "$114,841.73");
        assert_eq!(cost(0.004), "$0.00");
        assert_eq!(cost(1_000_000.), "$1,000,000.00");
        assert_eq!(percent(1., 3.), "33.3%");
        assert_eq!(percent(1., 10_000.), "<0.1%");
        assert_eq!(percent(1., 0.), "0%");
        assert_eq!(agent("claude"), "Claude Code");
        assert_eq!(agent("kimi"), "Kimi");
    }
}
