pub fn is_safe_glossary_ip(ip: std::net::IpAddr, allow_loopback: bool) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return allow_loopback;
            }
            let octets = v4.octets();
            let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
            let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19);
            let is_reserved = (octets[0] & 0xF0) == 240;
            !(v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || is_cgnat
                || is_benchmark
                || is_reserved
                || octets[0] == 0)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_safe_glossary_ip(std::net::IpAddr::V4(mapped), allow_loopback);
            }
            if v6.is_loopback() {
                return allow_loopback;
            }
            let segments = v6.segments();
            let is_ula = (segments[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segments[0] & 0xffc0) == 0xfe80;
            let is_site_local = (segments[0] & 0xffc0) == 0xfec0;
            let is_doc = segments[0] == 0x2001 && segments[1] == 0x0db8;
            !(v6.is_multicast()
                || v6.is_unspecified()
                || is_ula
                || is_link_local
                || is_site_local
                || is_doc)
        }
    }
}

fn is_loopback_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

pub fn is_glossary_loopback_url(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        let trimmed = host.trim_matches(['[', ']']);
        let normalized = trimmed.trim_end_matches('.');
        normalized.eq_ignore_ascii_case("localhost")
            || normalized.to_ascii_lowercase().ends_with(".localhost")
            || trimmed
                .parse::<std::net::IpAddr>()
                .is_ok_and(is_loopback_ip)
    })
}

pub fn validate_glossary_source_url(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 2_048 {
        return Err("Glossary source URL must contain 1 to 2048 characters".into());
    }
    let url =
        reqwest::Url::parse(value).map_err(|_| "Glossary source URL is invalid".to_string())?;
    if url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Glossary source URL cannot contain credentials or a fragment".into());
    }
    if let Some(ip) = url.host_str().and_then(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .ok()
    }) && !is_safe_glossary_ip(ip, is_loopback_ip(ip))
    {
        return Err("Glossary source URL cannot target private or internal IP addresses".into());
    }
    if url.scheme() == "https" {
        return Ok(());
    }
    if url.scheme() == "http" && is_glossary_loopback_url(&url) {
        return Ok(());
    }
    Err("Glossary source URL must use HTTPS, except for loopback HTTP addresses".into())
}

pub fn validate_glossary_target_url(
    url: &reqwest::Url,
    allow_loopback: bool,
) -> Result<(), String> {
    validate_glossary_source_url(url.as_str())?;
    let is_loopback = is_glossary_loopback_url(url);
    if !allow_loopback {
        if is_loopback {
            return Err(
                "Remote glossary subscription cannot redirect to loopback addresses".into(),
            );
        }
        if url.scheme() != "https" {
            return Err("Remote glossary subscription must remain on HTTPS".into());
        }
    } else if !is_loopback {
        return Err("Loopback glossary subscription cannot redirect to non-loopback hosts".into());
    }
    Ok(())
}
