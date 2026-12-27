use std::net::IpAddr;

use jiff::civil::Date;
use regex::Regex;

use crate::{
    core::{Cell, FilterKind},
    i18n::{self, Text},
};

#[derive(Default)]
pub(in crate::ui) enum Query {
    #[default]
    Any,
    Name(Regex),
    Network(IpAddr, u8),
    Choices(Vec<Text>),
    Dates(Date, Date),
    Before(jiff::civil::DateTime),
    Invalid(Text),
}

impl Query {
    pub fn parse(kind: FilterKind, text: &str) -> Self {
        match kind {
            FilterKind::Regex if !text.is_empty() => Regex::new(text)
                .map(Self::Name)
                .unwrap_or(Self::Invalid(i18n::INVALID_REGEX)),
            FilterKind::Ip if !text.trim().is_empty() => {
                Self::network(text.trim()).unwrap_or(Self::Invalid(i18n::INVALID_IP))
            }
            _ => Self::Any,
        }
    }

    pub fn matches_text(&self, text: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Name(re) => re.is_match(text),
            _ => false,
        }
    }

    fn network(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix.parse::<u8>().ok()?)),
            None => (text, None),
        };
        let ip: IpAddr = address.parse().ok()?;
        let bits = if ip.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(bits);
        (prefix <= bits).then_some(Self::Network(ip, prefix))
    }

    pub fn toggle(&mut self, choice: Text) {
        if let Self::Choices(choices) = self {
            if choices.contains(&choice) {
                choices.retain(|&c| c != choice);
                if choices.is_empty() {
                    *self = Self::Any;
                }
            } else {
                choices.push(choice);
            }
        } else {
            *self = Self::Choices(vec![choice]);
        }
    }

    pub fn matches(&self, cell: &Cell) -> bool {
        match (self, cell) {
            (Self::Any, _) => true,
            (Self::Name(re), Cell::Value(name) | Cell::Link(_, name)) => re.is_match(name),
            (Self::Network(network, prefix), Cell::Value(address)) => {
                let common = match (network, address.parse::<IpAddr>()) {
                    (IpAddr::V4(a), Ok(IpAddr::V4(b))) => {
                        (a.to_bits() ^ b.to_bits()).leading_zeros()
                    }
                    (IpAddr::V6(a), Ok(IpAddr::V6(b))) => {
                        (a.to_bits() ^ b.to_bits()).leading_zeros()
                    }
                    _ => return false,
                };
                common >= u32::from(*prefix)
            }
            (Self::Choices(choices), Cell::Label(label)) => choices.contains(label),
            (Self::Dates(start, end), Cell::DateTime { utc, .. }) => {
                (*start..=*end).contains(&utc.date())
            }
            (Self::Before(cutoff), Cell::DateTime { utc, .. }) => utc < cutoff,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn resource_links_are_filtered_by_the_displayed_path() {
        let kind = crate::core::ResourceKind {
            id: "pods",
            label: crate::i18n::PODS,
            namespaced: true,
        };
        let cell = Cell::Link(kind, "dev/db".into());
        assert!(Query::parse(FilterKind::Regex, "^dev/").matches(&cell));
        assert!(!Query::parse(FilterKind::Regex, "^prod/").matches(&cell));
    }

    #[test]
    fn ip_matches_exact_addresses_and_cidr_within_one_family() {
        let matches = |network, ip: &str| {
            Query::parse(FilterKind::Ip, network).matches(&Cell::Value(ip.into()))
        };
        assert!(matches("10.2.3.4", "10.2.3.4"));
        assert!(!matches("10.2.3.4", "10.2.3.40"));
        assert!(matches("10.2.3.0/25", "10.2.3.127"));
        assert!(!matches("10.2.3.0/25", "10.2.3.128"));
        assert!(matches("2001:0db8::1", "2001:db8::1"));
        assert!(matches("2001:db8::/32", "2001:db8:1::1"));
        assert!(!matches("::/0", "10.2.3.4"));
        assert!(!matches("0.0.0.0/0", "—"));
        assert!(matches("", "—"));
        for bad in ["10.0.0.256", "10.2.3.4/33", "::/129", "::/"] {
            assert!(matches!(
                Query::parse(FilterKind::Ip, bad),
                Query::Invalid(_)
            ));
        }
    }

    #[test]
    fn dates_include_both_days_but_not_missing_dates() {
        let range = Query::Dates(date(2024, 2, 29), date(2024, 3, 1));
        let day = |utc: Date| Cell::DateTime {
            utc: utc.at(23, 59, 59, 0),
            text: String::new(),
        };
        assert!(range.matches(&day(date(2024, 2, 29))));
        assert!(range.matches(&day(date(2024, 3, 1))));
        assert!(!range.matches(&day(date(2024, 3, 2))));
        assert!(!range.matches(&Cell::Value("—".into())));
    }
}
