use reqwest::header::HeaderName;

struct Factory;

impl Factory {
    fn from_bytes(raw: &[u8]) -> HeaderName {
        HeaderName::from_bytes(raw).unwrap()
    }
}

pub(crate) fn keys(raw: &str) -> [HeaderName; 2] {
    [
        Factory::from_bytes(raw.as_bytes()),
        include_str!("key.txt")
            .trim()
            .parse::<HeaderName>()
            .unwrap(),
    ]
}
