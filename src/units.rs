const SYMBOLS: [&str; 7] = ["B", "kB", "MB", "GB", "TB", "PB", "EB"];

fn decimal(bytes: u64) -> (String, &'static str) {
    if bytes < 1_000 {
        return (bytes.to_string(), SYMBOLS[0]);
    }

    let mut scale = 1_000_u64;
    let mut index = 1;
    while bytes / scale >= 1_000 {
        scale *= 1_000;
        index += 1;
    }
    // Select the unit from the exact byte count, never from a rounded float.
    // At the upper edge, avoid showing 1000.00 before the next unit begins.
    let hundredths =
        ((u128::from(bytes) * 100 + u128::from(scale / 2)) / u128::from(scale)).min(99_999);
    let value = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    (value, SYMBOLS[index])
}

pub fn rate(bytes_per_second: u64) -> crate::Speed {
    let (value, unit) = decimal(bytes_per_second);
    crate::Speed {
        value: value.into(),
        unit: format!("{unit}/s").into(),
    }
}

pub fn amount(bytes: u64) -> String {
    let (value, unit) = decimal(bytes);
    let compact = value.strip_suffix(".00").unwrap_or(&value);
    format!("{compact} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_only_at_decimal_boundaries() {
        for (bytes, value, unit) in [
            (0, "0", "B/s"),
            (999, "999", "B/s"),
            (1_000, "1.00", "kB/s"),
            (500_000, "500.00", "kB/s"),
            (999_999, "999.99", "kB/s"),
            (1_000_000, "1.00", "MB/s"),
            (999_999_999, "999.99", "MB/s"),
            (1_000_000_000, "1.00", "GB/s"),
            (1_024_000_000, "1.02", "GB/s"),
            (1_000_000_000_000, "1.00", "TB/s"),
            (1_000_000_000_000_000, "1.00", "PB/s"),
            (1_000_000_000_000_000_000, "1.00", "EB/s"),
            (u64::MAX, "18.45", "EB/s"),
        ] {
            let result = rate(bytes);
            assert_eq!(result.value, value, "{bytes} B/s");
            assert_eq!(result.unit, unit, "{bytes} B/s");
        }
    }

    #[test]
    fn rounds_half_up_and_keeps_totals_distinct_from_rates() {
        assert_eq!(amount(999), "999 B");
        assert_eq!(amount(1_004), "1 kB");
        assert_eq!(amount(1_005), "1.01 kB");
        assert_eq!(amount(18_400_000), "18.40 MB");
        assert_eq!(amount(42_000_000_000), "42 GB");
    }
}
