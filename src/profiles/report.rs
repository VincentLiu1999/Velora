use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    pub nodes: Vec<Node>,
    pub issues: u8,
    pub usage: Option<Usage>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Usage {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

impl Usage {
    fn used(self) -> Option<u64> {
        self.upload?.checked_add(self.download?)
    }
}

// UTC, with no locale or DST ambiguity. Unix seconds through year 9999.
fn expiration(seconds: u64) -> Option<String> {
    if !(1..=253_402_300_799).contains(&seconds) {
        return None;
    }
    let days = seconds / 86_400;
    let mut year = 1970 + 400 * (days / 146_097);
    let mut day = days % 146_097;
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    loop {
        let length = 365 + u64::from(leap(year));
        if day < length {
            break;
        }
        day -= length;
        year += 1;
    }
    let feb = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if day < length {
            break;
        }
        day -= length;
        month += 1;
    }
    Some(format!(
        "{year:04}-{month:02}-{:02} {:02}:{:02} UTC",
        day + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60
    ))
}

pub(super) fn present(ui: &Profiles<'_>, catalog: Option<&Catalog>) {
    let usage = catalog.and_then(|c| c.usage).unwrap_or_default();
    let amount = |bytes: Option<u64>| bytes.map(crate::units::amount).unwrap_or_default().into();
    ui.set_used(amount(usage.used()));
    ui.set_total(amount(usage.total));
    ui.set_expires(usage.expire.and_then(expiration).unwrap_or_default().into());
    ui.set_issues(catalog.and_then(|c| c.issues).map_or(-1, i32::from));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_utc_and_never_invent_a_usage_counter() {
        assert_eq!(expiration(0), None);
        assert_eq!(
            expiration(951_782_400).as_deref(),
            Some("2000-02-29 00:00 UTC")
        );
        assert_eq!(
            expiration(4_107_542_400).as_deref(),
            Some("2100-03-01 00:00 UTC")
        );
        assert_eq!(
            expiration(253_402_300_799).as_deref(),
            Some("9999-12-31 23:59 UTC")
        );
        assert_eq!(expiration(u64::MAX), None);
        let mut usage = Usage {
            upload: Some(1),
            ..Default::default()
        };
        assert_eq!(usage.used(), None);
        usage.download = Some(u64::MAX);
        assert_eq!(usage.used(), None);
        usage.download = Some(0);
        assert_eq!(usage.used(), Some(1));
    }
}
