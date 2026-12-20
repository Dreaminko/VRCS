use crate::config::validation::validate_glossary;
use crate::config::{
    GlossaryCategory, GlossaryConfig, GlossaryEntry, GlossarySource, is_glossary_loopback_url,
    validate_glossary_entries, validate_glossary_source_url, validate_glossary_target_url,
};

#[test]
fn validates_glossary_sources_and_subscription_urls() {
    let entry = |source: &str, case_sensitive| GlossaryEntry {
        source: source.into(),
        target: None,
        category: GlossaryCategory::Custom,
        case_sensitive,
        ..Default::default()
    };
    let mut glossary = GlossaryConfig {
        sources: vec![
            GlossarySource::Local {
                id: "local".into(),
                name: "Local glossary".into(),
                enabled: true,
            },
            GlossarySource::Subscription {
                id: "remote".into(),
                url: "https://example.com/glossary.json".into(),
                display_name: None,
                enabled: true,
            },
        ],
        ..Default::default()
    };
    assert!(validate_glossary(&glossary).is_ok());

    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "http://127.0.0.1:8080/glossary.json".into();
    }
    assert!(validate_glossary(&glossary).is_ok());
    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "http://example.com/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source URL must use HTTPS, except for loopback HTTP addresses"
    );
    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "https://192.168.1.50/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source URL cannot target private or internal IP addresses"
    );

    if let GlossarySource::Subscription { id, url, .. } = &mut glossary.sources[1] {
        *id = " local ".into();
        *url = "https://example.com/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source id must be unique: local"
    );

    let mut entries = vec![entry("VRChat", false), entry("vrchat", false)];
    assert_eq!(
        validate_glossary_entries(&entries, "Local glossary").unwrap_err(),
        "Local glossary contains a duplicate source term: vrchat"
    );
    entries[1].case_sensitive = true;
    assert!(validate_glossary_entries(&entries, "Local glossary").is_ok());
    entries[1].source = "line\nbreak".into();
    assert_eq!(
        validate_glossary_entries(&entries, "Local glossary").unwrap_err(),
        "Local glossary source must contain 1 to 200 single-line characters"
    );
}

#[test]
fn glossary_loopback_and_target_url_validation_enforces_trust_zones() {
    for loopback in [
        "http://localhost/glossary.json",
        "http://LOCALHOST:8080/glossary.json",
        "http://localhost./glossary.json",
        "http://sub.localhost/glossary.json",
        "http://127.0.0.1:8080/glossary.json",
        "http://127.0.0.2/glossary.json",
        "http://[::1]:8080/glossary.json",
        "https://[::1]/glossary.json",
        "http://[::ffff:127.0.0.1]:8080/glossary.json",
        "https://[::ffff:127.0.0.2]/glossary.json",
    ] {
        let parsed = reqwest::Url::parse(loopback).unwrap();
        assert!(
            is_glossary_loopback_url(&parsed),
            "expected loopback URL: {loopback}"
        );
        assert!(
            validate_glossary_source_url(loopback).is_ok(),
            "expected explicit loopback URL to be allowed: {loopback}"
        );
        assert!(
            validate_glossary_target_url(&parsed, false).is_err(),
            "expected remote trust zone to reject loopback URL: {loopback}"
        );
        assert!(
            validate_glossary_target_url(&parsed, true).is_ok(),
            "expected loopback trust zone to allow loopback URL: {loopback}"
        );
    }

    for remote_https in [
        "https://example.com/glossary.json",
        "https://8.8.8.8/glossary.json",
        "https://[::ffff:8.8.8.8]/glossary.json",
    ] {
        let parsed = reqwest::Url::parse(remote_https).unwrap();
        assert!(
            !is_glossary_loopback_url(&parsed),
            "expected non-loopback URL: {remote_https}"
        );
        assert!(validate_glossary_target_url(&parsed, false).is_ok());
        assert!(validate_glossary_target_url(&parsed, true).is_err());
    }

    let http_downgrade = reqwest::Url::parse("http://example.com/glossary.json").unwrap();
    assert!(!is_glossary_loopback_url(&http_downgrade));
    assert!(validate_glossary_target_url(&http_downgrade, false).is_err());

    let mapped_private = reqwest::Url::parse("https://[::ffff:10.0.0.1]/glossary.json").unwrap();
    assert!(!is_glossary_loopback_url(&mapped_private));
    assert!(validate_glossary_source_url(mapped_private.as_str()).is_err());
    assert!(validate_glossary_target_url(&mapped_private, false).is_err());
    assert!(validate_glossary_target_url(&mapped_private, true).is_err());
}
