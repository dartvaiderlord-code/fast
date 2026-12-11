// Domain list ported from Rowser compat-0.54.2.
const DOMAINS: &[&str] = &[
    "adcolony.com",
    "adform.net",
    "adfox.ru",
    "adition.com",
    "adnxs.com",
    "adroll.com",
    "ads.vk.com",
    "ads.yahoo.com",
    "adsrvr.org",
    "advertising.com",
    "an.yandex.ru",
    "bidswitch.net",
    "casalemedia.com",
    "criteo.com",
    "criteo.net",
    "doubleclick.net",
    "googleadservices.com",
    "googlesyndication.com",
    "indexexchange.com",
    "inmobi.com",
    "media.net",
    "openx.net",
    "outbrain.com",
    "pubmatic.com",
    "quantserve.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "smartadserver.com",
    "taboola.com",
    "yieldmo.com",
];

// WebView2 globs match the entire URI. Only the parsed host in blocks() can deny a request.
pub fn resource_filters() -> impl Iterator<Item = String> {
    DOMAINS.iter().map(|domain| format!("*://*{domain}*"))
}

pub fn blocks(host: &str) -> bool {
    let mut name = host.trim_end_matches('.');
    loop {
        if DOMAINS.binary_search(&name).is_ok() {
            return true;
        }
        match name.split_once('.') {
            Some((_, parent)) => name = parent,
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domain_boundary_blocks_subdomains_only() {
        assert!(DOMAINS.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(resource_filters().count(), DOMAINS.len());
        assert!(blocks("a.b.doubleclick.net."));
        assert!(blocks("an.yandex.ru"));
        assert!(!blocks("notdoubleclick.net"));
        assert!(!blocks("doubleclick.net.example.org"));
        assert!(!blocks("www.youtube.com"));
    }
}
