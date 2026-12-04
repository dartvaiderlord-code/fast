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
        assert!(blocks("a.b.doubleclick.net."));
        assert!(blocks("an.yandex.ru"));
        assert!(!blocks("notdoubleclick.net"));
        assert!(!blocks("doubleclick.net.example.org"));
        assert!(!blocks("www.youtube.com"));
    }
}
